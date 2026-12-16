use std::time::Duration;

use axum::response::sse::{Event, KeepAlive, Sse};
use futures::Stream;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{auth::CurrentUser, error::AppError, state::AppState};

#[derive(Debug, Deserialize)]
pub struct SendPayload {
    pub message: String,
    pub chat_session_id: Option<i64>,
    pub model_id: Option<i64>,
}

#[derive(Debug, Serialize)]
struct ChatChunk<'a> {
    chunk: &'a str,
}

#[derive(Debug, Serialize)]
struct ToolCallEvent<'a> {
    id: &'a str,
    name: &'a str,
    arguments: Value,
    status: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
}

#[derive(Debug, Serialize)]
struct ToolEvent<'a> {
    tool_call: ToolCallEvent<'a>,
}

pub async fn send(
    axum::extract::State(state): axum::extract::State<AppState>,
    user: CurrentUser,
    axum::Json(payload): axum::Json<SendPayload>,
) -> Result<Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>>, AppError> {
    let message = payload.message.trim().to_string();
    if message.is_empty() {
        return Err(AppError::BadRequest("Pesan tidak boleh kosong.".into()));
    }

    let session_id = match payload.chat_session_id {
        Some(id) => {
            let owned: Option<(i64,)> =
                sqlx::query_as("SELECT id FROM chat_sessions WHERE id = $1 AND user_id = $2")
                    .bind(id)
                    .bind(user.id)
                    .fetch_optional(&state.db)
                    .await?;
            owned
                .ok_or_else(|| AppError::NotFound("Sesi tidak ditemukan.".into()))?
                .0
        }
        None => {
            let title: String = message.chars().take(120).collect();
            let (id,): (i64,) = sqlx::query_as(
                "INSERT INTO chat_sessions (user_id, title, created_at, updated_at)
                 VALUES ($1, $2, now(), now()) RETURNING id",
            )
            .bind(user.id)
            .bind(title)
            .fetch_one(&state.db)
            .await?;
            id
        }
    };

    sqlx::query(
        "INSERT INTO chat_messages (chat_session_id, role, content, created_at, updated_at)
         VALUES ($1, 'user', $2, now(), now())",
    )
    .bind(session_id)
    .bind(&message)
    .execute(&state.db)
    .await?;

    // Sumber data dibaca sekali per permintaan untuk menyusun daftar pada prompt,
    // lalu tiap tool boleh memilih database lain lewat database_code.
    let mut sources = crate::datasource::active_sources(&state).await?;

    // Izin tabel per peran dibaca sekali, lalu dipakai untuk menyaring sumber data
    // dan memeriksa setiap pertanyaan yang dijalankan.
    let permissions = crate::rbac::load(&state, &user).await?;
    crate::rbac::ensure_question_in_scope(&permissions, &sources, &message)?;

    // Pengguna biasa hanya melihat sumber data yang diizinkan perannya.
    if !permissions.is_unrestricted() {
        sources.retain(|source| permissions.allows_source(&source.code));
        if sources.is_empty() {
            return Err(AppError::Forbidden(crate::rbac::DENIED_MESSAGE.into()));
        }
    }

    // Daftar nama tabel ikut dikirim ke model seperti pada aplikasi lama, supaya
    // model tidak menebak-nebak nama tabel saat menyusun pertanyaan.
    for info in sources.iter_mut() {
        if let Ok(source) = crate::datasource::source_for(&state, Some(&info.code)).await {
            if let Ok(names) = crate::datasource::table_names(&source).await {
                info.tables = names;
            }
        }
    }

    // Pengguna terbatas hanya diberi daftar tabel yang boleh dibacanya.
    if !permissions.is_unrestricted() {
        for info in sources.iter_mut() {
            let allowed = permissions.allowed_tables(&info.code);
            if !allowed.is_empty() {
                info.tables = allowed;
            }
        }
    }

    let default_label = match sources.first() {
        Some(first) => first.label.clone(),
        None => "database aplikasi".to_string(),
    };
    tracing::info!(sources = sources.len(), default = %default_label, "analisis dimulai");

    let mut history = load_history(&state, session_id, &sources).await?;
    let ai_config = crate::ai_client::resolve(&state, &user, payload.model_id).await?;
    let app = state.clone();
    let cfg = state.config.clone();

    let stream = async_stream::stream! {
        yield Ok(Event::default().data(json!({
            "chat_session_id": session_id.to_string(),
            "detected_language": detect_language(&message),
        }).to_string()));

        let mut assistant_text = String::new();
        let mut tool_results: Vec<Value> = Vec::new();
        let tools = crate::tools::tool_definitions();

        yield Ok(Event::default().data(json!({ "chunk": "", "status": "thinking" }).to_string()));

        // Satu langkah tambahan di akhir dipakai khusus untuk menulis jawaban.
        // Tanpa ini, langkah terakhir habis untuk memanggil tool dan pengguna
        // tidak pernah menerima kesimpulan.
        let mut key_index = 0usize;
        'steps: for step in 0..=cfg.max_agent_steps {
            let final_step = step == cfg.max_agent_steps;

            let messages_for_call: Vec<Value> = if final_step {
                let mut closing = history.clone();
                closing.push(json!({
                    "role": "user",
                    "content": "Berikan jawaban akhir sekarang berdasarkan data yang sudah Anda peroleh. \
                                Jangan memanggil tool lagi. Ringkas, langsung pada intinya, dan jangan \
                                mengulang tabel data karena sudah tampil di layar."
                }));
                closing
            } else {
                history.clone()
            };
            let tools_for_call = if final_step { None } else { Some(&tools) };

            let reply = loop {
                if key_index >= ai_config.keys.len() {
                    let msg = "Mohon maaf, semua kuota API untuk layanan ini telah habis. Silakan coba kembali besok atau hubungi Administrator Sistem.";
                    yield Ok(Event::default().data(json!(ChatChunk { chunk: msg }).to_string()));
                    assistant_text.push_str(msg);
                    break 'steps;
                }
                let key = ai_config.keys[key_index].clone();
                match crate::ai_client::call_provider(
                    &app,
                    &ai_config,
                    &key.secret,
                    &messages_for_call,
                    tools_for_call,
                )
                .await
                {
                    Ok(reply) => {
                        crate::ai_client::record_key_success(&app, &key, reply.total_tokens).await;
                        break reply;
                    }
                    Err(err) if err.quota => {
                        crate::ai_client::mark_key_limit(&app, &key).await;
                        key_index += 1;
                        if key_index >= ai_config.keys.len() {
                            let msg = "Mohon maaf, semua kuota API untuk layanan ini telah habis. Silakan coba kembali besok atau hubungi Administrator Sistem.";
                            yield Ok(Event::default().data(json!(ChatChunk { chunk: msg }).to_string()));
                            assistant_text.push_str(msg);
                            break 'steps;
                        }
                    }
                    Err(err) => {
                        yield Ok(Event::default().data(json!(ChatChunk { chunk: &err.message }).to_string()));
                        assistant_text.push_str(&err.message);
                        break 'steps;
                    }
                }
            };

            let content = reply.text;
            let tool_calls = reply.tool_calls;

            if !content.is_empty() {
                assistant_text.push_str(&content);
                for piece in content.as_bytes().chunks(48) {
                    if let Ok(text) = std::str::from_utf8(piece) {
                        yield Ok(Event::default().data(json!(ChatChunk { chunk: text }).to_string()));
                        tokio::time::sleep(Duration::from_millis(8)).await;
                    }
                }
            }

            if tool_calls.is_empty() || final_step {
                break;
            }

            let assistant_message = json!({
                "role": "assistant",
                "content": if content.is_empty() { Value::Null } else { json!(content) },
                "tool_calls": tool_calls.iter().map(|call| json!({
                    "id": call.id,
                    "type": "function",
                    "function": { "name": call.name, "arguments": call.arguments_raw }
                })).collect::<Vec<Value>>(),
            });
            let mut followup_messages: Vec<Value> = vec![assistant_message];

            for call in tool_calls {
                let call_id = call.id.clone();
                let name = call.name.clone();
                let args_raw = call.arguments_raw.clone();
                let args: Value = serde_json::from_str(&args_raw).unwrap_or_else(|_| json!({}));

                yield Ok(Event::default().data(json!(ToolEvent {
                    tool_call: ToolCallEvent {
                        id: &call_id,
                        name: &name,
                        arguments: args.clone(),
                        status: "running",
                        result: None,
                    }
                }).to_string()));

                let default_code = sources.first().map(|s| s.code.clone());
                let outcome = match crate::rbac::check_tool_call(
                    &permissions,
                    default_code.as_deref(),
                    &args,
                    &name,
                ) {
                    Ok(()) => crate::tools::execute(&app, &user, &args, &name).await,
                    Err(err) => Err(err),
                };
                let (result, status) = match outcome {
                    Ok((data, _summary, used)) => {
                        // Kolom uang ikut dikirim agar tampilan memakai format Rupiah.
                        let currency = data
                            .get("currency_columns")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        (
                            json!({
                                "tool_name": name,
                                "data": data,
                                "currency_columns": currency,
                                "label": used.label,
                                "is_probe": false,
                            }),
                            "success",
                        )
                    }
                    Err(err) => (
                        json!({ "tool_name": name, "data": { "error": err.to_string() } }),
                        "error",
                    ),
                };

                // Bukti disimpan agar tabel hasil tetap tampil setelah halaman dimuat ulang.
                tool_results.push(result.clone());

                yield Ok(Event::default().data(json!(ToolEvent {
                    tool_call: ToolCallEvent {
                        id: &call_id,
                        name: &name,
                        arguments: args.clone(),
                        status,
                        result: Some(result.clone()),
                    }
                }).to_string()));

                followup_messages.push(json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "content": result["data"].to_string(),
                }));
            }

            history.extend(followup_messages);
        }

        // Jawaban kosong tidak disimpan agar riwayat tidak berisi gelembung hampa.
        if !assistant_text.trim().is_empty() {
            let evidence = if tool_results.is_empty() {
                None
            } else {
                Some(Value::Array(tool_results).to_string())
            };

            let _ = sqlx::query(
                "INSERT INTO chat_messages (chat_session_id, role, content, tool_results, created_at, updated_at)
                 VALUES ($1, 'assistant', $2, $3, now(), now())",
            )
            .bind(session_id)
            .bind(&assistant_text)
            .bind(evidence)
            .execute(&app.db)
            .await;
        }

        let _ = sqlx::query("UPDATE chat_sessions SET updated_at = now() WHERE id = $1")
            .bind(session_id)
            .execute(&app.db)
            .await;

        yield Ok(Event::default().data(json!({ "done": true }).to_string()));
        yield Ok(Event::default().data("[DONE]"));
    };

    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

pub fn detect_language(text: &str) -> &'static str {
    const ID_WORDS: [&str; 24] = [
        "yang",
        "dan",
        "untuk",
        "dengan",
        "dari",
        "berapa",
        "apa",
        "bagaimana",
        "tampilkan",
        "bulan",
        "tahun",
        "penjualan",
        "data",
        "total",
        "tabel",
        "tolong",
        "buat",
        "lihat",
        "berapa",
        "per",
        "ini",
        "itu",
        "adalah",
        "pada",
    ];
    const EN_WORDS: [&str; 18] = [
        "the", "and", "for", "with", "from", "how", "what", "show", "month", "year", "sales",
        "total", "table", "please", "make", "see", "this", "that",
    ];

    let lowered = text.to_lowercase();
    let words: Vec<&str> = lowered
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();

    let mut id_score = 0;
    let mut en_score = 0;

    for word in &words {
        if ID_WORDS.contains(word) {
            id_score += 1;
        }
        if EN_WORDS.contains(word) {
            en_score += 1;
        }
    }

    if en_score > id_score {
        "en"
    } else {
        "id"
    }
}

async fn load_history(
    state: &AppState,
    session_id: i64,
    sources: &[crate::datasource::SourceInfo],
) -> Result<Vec<Value>, AppError> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT role, content FROM chat_messages
         WHERE chat_session_id = $1 ORDER BY created_at ASC, id ASC",
    )
    .bind(session_id)
    .fetch_all(&state.db)
    .await?;

    let mut messages = vec![json!({
        "role": "system",
        "content": crate::tools::system_prompt(state, sources),
    })];

    for (role, content) in rows {
        if let Some(content) = content {
            if !content.trim().is_empty() {
                messages.push(json!({ "role": role, "content": content }));
            }
        }
    }

    Ok(messages)
}
