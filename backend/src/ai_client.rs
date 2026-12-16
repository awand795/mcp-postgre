//! Pemanggilan penyedia AI (OpenAI-compatible, Claude, Gemini) beserta pemilihan
//! model dan rotasi kunci API per pengguna, mengikuti `ApiKeyResolver` Laravel.

use serde_json::{json, Value};

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::state::AppState;

#[derive(Clone, Debug)]
pub struct KeyEntry {
    /// Id baris `ai_api_keys`; `None` untuk kunci cadangan dari environment.
    pub id: Option<i64>,
    pub secret: String,
}

#[derive(Clone, Debug)]
pub struct ResolvedConfig {
    pub model_name: String,
    pub provider_code: String,
    pub base_url: String,
    pub keys: Vec<KeyEntry>,
    pub max_tokens: u32,
}

#[derive(Clone, Debug)]
pub struct ToolCallItem {
    pub id: String,
    pub name: String,
    /// Argumen dalam bentuk teks JSON, siap dimasukkan ke riwayat.
    pub arguments_raw: String,
}

#[derive(Clone, Debug)]
pub struct ProviderReply {
    pub text: String,
    pub tool_calls: Vec<ToolCallItem>,
    pub total_tokens: i64,
}

#[derive(Debug)]
pub struct ProviderError {
    pub quota: bool,
    pub message: String,
}

impl ProviderError {
    fn other(message: impl Into<String>) -> Self {
        Self {
            quota: false,
            message: message.into(),
        }
    }
}

fn default_base_url(code: &str) -> String {
    match code {
        "openai" => "https://api.openai.com/v1".into(),
        "claude" | "anthropic" => "https://api.anthropic.com/v1".into(),
        "gemini" | "google" => "https://generativelanguage.googleapis.com/v1beta".into(),
        "mistral" => "https://api.mistral.ai/v1".into(),
        "groq" => "https://api.groq.com/openai/v1".into(),
        "openrouter" => "https://openrouter.ai/api/v1".into(),
        "deepseek" => "https://api.deepseek.com/v1".into(),
        _ => "https://api.openai.com/v1".into(),
    }
}

fn provider_kind(code: &str) -> &'static str {
    match code.to_lowercase().as_str() {
        "claude" | "anthropic" => "claude",
        "gemini" | "google" => "gemini",
        _ => "openai",
    }
}

fn decrypt_key(state: &AppState, raw: &str) -> String {
    match state.config.app_key.as_deref().and_then(|key| crate::crypt::LaravelKey::parse(key).ok()) {
        Some(key) => key.decrypt_if_encrypted(raw),
        None => raw.to_string(),
    }
}

struct ModelRow {
    model_name: String,
    provider_code: String,
    base_url: Option<String>,
    provider_id: i64,
}

async fn find_model(
    state: &AppState,
    user: &CurrentUser,
    requested: Option<i64>,
) -> Result<Option<ModelRow>, AppError> {
    let base = "SELECT m.model_name, p.code, p.base_url, p.id
                FROM ai_models m
                JOIN ai_providers p ON p.id = m.provider_id
                JOIN user_ai_models um ON um.model_id = m.id
                WHERE um.user_id = $1 AND COALESCE(um.is_enabled, true)
                  AND m.is_active = true AND p.is_active = true";
    let row: Option<(String, String, Option<String>, i64)> = match requested {
        Some(id) => {
            sqlx::query_as(&format!("{base} AND m.id = $2 LIMIT 1"))
                .bind(user.id)
                .bind(id)
                .fetch_optional(&state.db)
                .await?
        }
        None => {
            // Pengguna yang belum diberi model tidak dapat memakai model apa pun,
            // kecuali admin yang boleh memakai model aktif pertama.
            let assigned: Option<(String, String, Option<String>, i64)> = sqlx::query_as(&format!(
                "{base} ORDER BY p.id, m.id LIMIT 1"
            ))
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
            if assigned.is_some() {
                assigned
            } else if user.is_admin || user.is_super_admin {
                sqlx::query_as(
                    "SELECT m.model_name, p.code, p.base_url, p.id
                     FROM ai_models m JOIN ai_providers p ON p.id = m.provider_id
                     WHERE m.is_active = true AND p.is_active = true
                     ORDER BY p.id, m.id LIMIT 1",
                )
                .fetch_optional(&state.db)
                .await?
            } else {
                None
            }
        }
    };

    Ok(row.map(|(model_name, provider_code, base_url, provider_id)| ModelRow {
        model_name,
        provider_code,
        base_url,
        provider_id,
    }))
}

/// Memilih model, kunci API, dan batas token untuk satu permintaan obrolan.
pub async fn resolve(
    state: &AppState,
    user: &CurrentUser,
    requested: Option<i64>,
) -> Result<ResolvedConfig, AppError> {
    if let Some(id) = requested {
        // Bila id diminta tetapi bukan milik pengguna, tolak dengan jelas.
        let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM ai_models WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
        if exists.is_none() {
            return Err(AppError::NotFound("Model AI tidak ditemukan.".into()));
        }
    }

    let model = find_model(state, user, requested).await?;

    let (model_name, provider_code, base_url, provider_id) = match model {
        Some(model) => {
            let code = model.provider_code.clone();
            let base = model
                .base_url
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| default_base_url(&code));
            (model.model_name, code, base, Some(model.provider_id))
        }
        None => {
            if requested.is_some() {
                return Err(AppError::Forbidden(
                    "Model AI ini tidak tersedia untuk akun Anda.".into(),
                ));
            }
            (
                state.config.ai_model.clone(),
                "openai".to_string(),
                state.config.ai_base_url.clone(),
                None,
            )
        }
    };

    // Kunci yang ditugaskan ke pengguna untuk penyedia model ini.
    let key_rows: Vec<(i64, String)> = if let Some(provider_id) = provider_id {
        sqlx::query_as(
            "SELECT k.id, k.api_key
             FROM user_ai_keys uk
             JOIN ai_api_keys k ON k.id = uk.api_key_id
             WHERE uk.user_id = $1 AND COALESCE(uk.is_enabled, true)
               AND k.provider_id = $2 AND k.is_active = true
             ORDER BY COALESCE(k.limit_reached, false) ASC,
                      COALESCE(k.usage_count, 0) ASC, k.id ASC",
        )
        .bind(user.id)
        .bind(provider_id)
        .fetch_all(&state.db)
        .await?
    } else {
        Vec::new()
    };

    let mut keys: Vec<KeyEntry> = key_rows
        .into_iter()
        .map(|(id, raw)| KeyEntry {
            id: Some(id),
            secret: decrypt_key(state, &raw),
        })
        .collect();

    if keys.is_empty() {
        if let Some(api_key) = state.config.ai_api_key.clone() {
            keys.push(KeyEntry {
                id: None,
                secret: api_key,
            });
        }
    }

    if keys.is_empty() {
        return Err(AppError::Forbidden(
            "Mohon maaf, akses layanan analisis AI belum dikonfigurasi. Harap hubungi Administrator Sistem.".into(),
        ));
    }

    let row: Option<(Option<i32>,)> = sqlx::query_as("SELECT max_tokens FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
    let max_tokens = row
        .and_then(|(value,)| value)
        .filter(|value| *value > 0)
        .unwrap_or(32768) as u32;

    Ok(ResolvedConfig {
        model_name,
        provider_code: provider_code.to_lowercase(),
        base_url: base_url.trim_end_matches('/').to_string(),
        keys,
        max_tokens,
    })
}

/// Model aktif yang bisa dipilih pengguna aktif.
#[derive(Debug, serde::Serialize)]
pub struct AvailableModel {
    pub id: i64,
    pub model_name: String,
    pub display_name: String,
    pub provider_code: String,
    pub provider_name: String,
}

pub async fn available_models(
    axum::extract::State(state): axum::extract::State<AppState>,
    user: CurrentUser,
) -> Result<axum::Json<Vec<AvailableModel>>, AppError> {
    let mut rows: Vec<(i64, String, String, String, String)> = sqlx::query_as(
        "SELECT m.id, m.model_name, m.display_name, p.code, p.name
         FROM user_ai_models um
         JOIN ai_models m ON m.id = um.model_id
         JOIN ai_providers p ON p.id = m.provider_id
         WHERE um.user_id = $1 AND COALESCE(um.is_enabled, true)
           AND m.is_active = true AND p.is_active = true
         ORDER BY p.name, m.display_name",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;

    if rows.is_empty() && (user.is_admin || user.is_super_admin) {
        rows = sqlx::query_as(
            "SELECT m.id, m.model_name, m.display_name, p.code, p.name
             FROM ai_models m
             JOIN ai_providers p ON p.id = m.provider_id
             WHERE m.is_active = true AND p.is_active = true
             ORDER BY p.name, m.display_name",
        )
        .fetch_all(&state.db)
        .await?;
    }

    Ok(axum::Json(
        rows.into_iter()
            .map(
                |(id, model_name, display_name, provider_code, provider_name)| AvailableModel {
                    id,
                    model_name,
                    display_name,
                    provider_code,
                    provider_name,
                },
            )
            .collect(),
    ))
}

fn is_quota_error(body: &str) -> bool {
    let lowered = body.to_lowercase();
    lowered.contains("quota")
        || lowered.contains("rate limit")
        || lowered.contains("rate_limit")
        || lowered.contains("credit")
        || lowered.contains("billing")
        || lowered.contains("exceeded")
}

fn tool_schemas(tools: &Value) -> Vec<Value> {
    tools
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|tool| tool.get("function").cloned())
        .collect()
}

async fn call_openai_compatible(
    state: &AppState,
    config: &ResolvedConfig,
    secret: &str,
    messages: &[Value],
    tools: Option<&Value>,
) -> Result<ProviderReply, ProviderError> {
    let mut body = json!({
        "model": config.model_name,
        "messages": messages,
        "max_tokens": config.max_tokens,
        "stream": false,
    });
    if let Some(tools) = tools {
        body["tools"] = tools.clone();
        body["tool_choice"] = json!("auto");
    }

    let response = state
        .http
        .post(format!("{}/chat/completions", config.base_url))
        .bearer_auth(secret)
        .json(&body)
        .send()
        .await
        .map_err(|err| ProviderError::other(format!("Tidak bisa menghubungi layanan AI: {err}")))?;

    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(ProviderError {
            quota: status.as_u16() == 429 || is_quota_error(&text),
            message: format!("Layanan AI menolak permintaan (HTTP {}): {text}", status.as_u16()),
        });
    }

    let value: Value = serde_json::from_str(&text)
        .map_err(|err| ProviderError::other(format!("Respons AI tidak bisa dibaca: {err}")))?;

    let message = value["choices"][0]["message"].clone();
    let content = message["content"].as_str().unwrap_or("").to_string();
    let mut tool_calls = Vec::new();
    if let Some(calls) = message["tool_calls"].as_array() {
        for (index, call) in calls.iter().enumerate() {
            let id = call["id"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| format!("call_{index}"));
            let name = call["function"]["name"].as_str().unwrap_or("").to_string();
            let args = call["function"]["arguments"]
                .as_str()
                .unwrap_or("{}")
                .to_string();
            tool_calls.push(ToolCallItem {
                id,
                name,
                arguments_raw: args,
            });
        }
    }
    let total_tokens = value["usage"]["total_tokens"].as_i64().unwrap_or(0);

    Ok(ProviderReply {
        text: content,
        tool_calls,
        total_tokens,
    })
}

fn claude_messages(messages: &[Value]) -> (Option<String>, Vec<Value>) {
    let mut system_parts = Vec::new();
    let mut converted: Vec<Value> = Vec::new();

    for message in messages {
        let role = message["role"].as_str().unwrap_or("");
        match role {
            "system" => {
                if let Some(text) = message["content"].as_str() {
                    system_parts.push(text.to_string());
                }
            }
            "assistant" => {
                let mut blocks: Vec<Value> = Vec::new();
                if let Some(text) = message["content"].as_str() {
                    if !text.is_empty() {
                        blocks.push(json!({ "type": "text", "text": text }));
                    }
                }
                if let Some(calls) = message["tool_calls"].as_array() {
                    for call in calls {
                        let id = call["id"].as_str().unwrap_or("call");
                        let name = call["function"]["name"].as_str().unwrap_or("");
                        let args = call["function"]["arguments"]
                            .as_str()
                            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
                            .unwrap_or_else(|| json!({}));
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": id,
                            "name": name,
                            "input": args
                        }));
                    }
                }
                if blocks.is_empty() {
                    blocks.push(json!({ "type": "text", "text": "" }));
                }
                converted.push(json!({ "role": "assistant", "content": blocks }));
            }
            "tool" => {
                let tool_use_id = message["tool_call_id"].as_str().unwrap_or("");
                let content = message["content"].as_str().unwrap_or("");
                let block = json!({
                    "type": "tool_result",
                    "tool_use_id": tool_use_id,
                    "content": content
                });
                // Hasil beberapa tool berurutan digabung ke satu pesan pengguna.
                let merge = converted
                    .last_mut()
                    .filter(|last| last["role"] == "user" && last["content"].is_array());
                if let Some(last) = merge {
                    if let Some(items) = last["content"].as_array_mut() {
                        items.push(block);
                        continue;
                    }
                }
                converted.push(json!({ "role": "user", "content": [block] }));
            }
            _ => {
                let content = message["content"].clone();
                converted.push(json!({ "role": "user", "content": content }));
            }
        }
    }

    let system = if system_parts.is_empty() {
        None
    } else {
        Some(system_parts.join("\n\n"))
    };
    (system, converted)
}

async fn call_claude(
    state: &AppState,
    config: &ResolvedConfig,
    secret: &str,
    messages: &[Value],
    tools: Option<&Value>,
) -> Result<ProviderReply, ProviderError> {
    let (system, converted) = claude_messages(messages);
    let base = if config.base_url.is_empty() {
        default_base_url("claude")
    } else {
        config.base_url.clone()
    };
    let mut body = json!({
        "model": config.model_name,
        "max_tokens": config.max_tokens,
        "messages": converted,
    });
    if let Some(system) = system {
        body["system"] = json!(system);
    }
    if let Some(tools) = tools {
        let converted_tools: Vec<Value> = tool_schemas(tools)
            .into_iter()
            .map(|tool| {
                json!({
                    "name": tool["name"],
                    "description": tool["description"],
                    "input_schema": tool["parameters"].clone(),
                })
            })
            .collect();
        body["tools"] = Value::Array(converted_tools);
    }

    let response = state
        .http
        .post(format!("{base}/messages"))
        .header("x-api-key", secret)
        .header("anthropic-version", "2023-06-01")
        .json(&body)
        .send()
        .await
        .map_err(|err| ProviderError::other(format!("Tidak bisa menghubungi layanan AI: {err}")))?;

    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(ProviderError {
            quota: status.as_u16() == 429 || is_quota_error(&text),
            message: format!("Layanan AI menolak permintaan (HTTP {}): {text}", status.as_u16()),
        });
    }

    let value: Value = serde_json::from_str(&text)
        .map_err(|err| ProviderError::other(format!("Respons AI tidak bisa dibaca: {err}")))?;

    let mut result_text = String::new();
    let mut tool_calls = Vec::new();
    if let Some(blocks) = value["content"].as_array() {
        for (index, block) in blocks.iter().enumerate() {
            match block["type"].as_str().unwrap_or("") {
                "text" => {
                    if let Some(text) = block["text"].as_str() {
                        result_text.push_str(text);
                    }
                }
                "tool_use" => {
                    let input = block["input"].clone();
                    tool_calls.push(ToolCallItem {
                        id: block["id"]
                            .as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("call_{index}")),
                        name: block["name"].as_str().unwrap_or("").to_string(),
                        arguments_raw: input.to_string(),
                    });
                }
                _ => {}
            }
        }
    }
    let total_tokens = value["usage"]["input_tokens"].as_i64().unwrap_or(0)
        + value["usage"]["output_tokens"].as_i64().unwrap_or(0);

    Ok(ProviderReply {
        text: result_text,
        tool_calls,
        total_tokens,
    })
}

fn gemini_contents(messages: &[Value]) -> (Option<Value>, Vec<Value>) {
    let mut system_parts = Vec::new();
    let mut contents: Vec<Value> = Vec::new();
    let mut call_names: std::collections::HashMap<String, String> = std::collections::HashMap::new();

    for message in messages {
        let role = message["role"].as_str().unwrap_or("");
        match role {
            "system" => {
                if let Some(text) = message["content"].as_str() {
                    system_parts.push(text.to_string());
                }
            }
            "assistant" => {
                let mut parts: Vec<Value> = Vec::new();
                if let Some(text) = message["content"].as_str() {
                    if !text.is_empty() {
                        parts.push(json!({ "text": text }));
                    }
                }
                if let Some(calls) = message["tool_calls"].as_array() {
                    for call in calls {
                        let id = call["id"].as_str().unwrap_or("");
                        let name = call["function"]["name"].as_str().unwrap_or("");
                        call_names.insert(id.to_string(), name.to_string());
                        let args = call["function"]["arguments"]
                            .as_str()
                            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
                            .unwrap_or_else(|| json!({}));
                        parts.push(json!({ "functionCall": { "name": name, "args": args } }));
                    }
                }
                if parts.is_empty() {
                    parts.push(json!({ "text": "" }));
                }
                contents.push(json!({ "role": "model", "parts": parts }));
            }
            "tool" => {
                let call_id = message["tool_call_id"].as_str().unwrap_or("");
                let name = call_names.get(call_id).cloned().unwrap_or_default();
                let content = message["content"].as_str().unwrap_or("");
                let parsed: Value = serde_json::from_str(content).unwrap_or_else(|_| json!(content));
                let part = json!({
                    "functionResponse": {
                        "name": name,
                        "response": { "result": parsed }
                    }
                });
                let merge = contents
                    .last_mut()
                    .filter(|last| last["role"] == "user" && last["parts"].is_array());
                if let Some(last) = merge {
                    if let Some(parts) = last["parts"].as_array_mut() {
                        parts.push(part);
                        continue;
                    }
                }
                contents.push(json!({ "role": "user", "parts": [part] }));
            }
            _ => {
                let text = message["content"].as_str().unwrap_or("").to_string();
                contents.push(json!({ "role": "user", "parts": [{ "text": text }] }));
            }
        }
    }

    let system = if system_parts.is_empty() {
        None
    } else {
        Some(json!({ "parts": [{ "text": system_parts.join("\n\n") }] }))
    };
    (system, contents)
}

async fn call_gemini(
    state: &AppState,
    config: &ResolvedConfig,
    secret: &str,
    messages: &[Value],
    tools: Option<&Value>,
) -> Result<ProviderReply, ProviderError> {
    let (system, contents) = gemini_contents(messages);
    let base = if config.base_url.is_empty() {
        default_base_url("gemini")
    } else {
        config.base_url.clone()
    };
    let mut body = json!({
        "contents": contents,
        "generationConfig": { "maxOutputTokens": config.max_tokens }
    });
    if let Some(system) = system {
        body["systemInstruction"] = system;
    }
    if let Some(tools) = tools {
        let declarations: Vec<Value> = tool_schemas(tools)
            .into_iter()
            .map(|tool| {
                json!({
                    "name": tool["name"],
                    "description": tool["description"],
                    "parameters": tool["parameters"].clone(),
                })
            })
            .collect();
        body["tools"] = json!([{ "functionDeclarations": declarations }]);
    }

    let response = state
        .http
        .post(format!(
            "{base}/models/{}:generateContent?key={secret}",
            config.model_name
        ))
        .json(&body)
        .send()
        .await
        .map_err(|err| ProviderError::other(format!("Tidak bisa menghubungi layanan AI: {err}")))?;

    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(ProviderError {
            quota: status.as_u16() == 429 || is_quota_error(&text),
            message: format!("Layanan AI menolak permintaan (HTTP {}): {text}", status.as_u16()),
        });
    }

    let value: Value = serde_json::from_str(&text)
        .map_err(|err| ProviderError::other(format!("Respons AI tidak bisa dibaca: {err}")))?;

    let mut result_text = String::new();
    let mut tool_calls = Vec::new();
    if let Some(parts) = value["candidates"][0]["content"]["parts"].as_array() {
        for (index, part) in parts.iter().enumerate() {
            if let Some(text) = part["text"].as_str() {
                result_text.push_str(text);
            }
            if let Some(call) = part.get("functionCall") {
                tool_calls.push(ToolCallItem {
                    id: format!("call_{index}"),
                    name: call["name"].as_str().unwrap_or("").to_string(),
                    arguments_raw: call["args"].clone().to_string(),
                });
            }
        }
    }
    let total_tokens = value["usageMetadata"]["totalTokenCount"].as_i64().unwrap_or(0);

    Ok(ProviderReply {
        text: result_text,
        tool_calls,
        total_tokens,
    })
}

/// Memanggil penyedia yang dipilih dengan satu kunci.
pub async fn call_provider(
    state: &AppState,
    config: &ResolvedConfig,
    secret: &str,
    messages: &[Value],
    tools: Option<&Value>,
) -> Result<ProviderReply, ProviderError> {
    match provider_kind(&config.provider_code) {
        "claude" => call_claude(state, config, secret, messages, tools).await,
        "gemini" => call_gemini(state, config, secret, messages, tools).await,
        _ => call_openai_compatible(state, config, secret, messages, tools).await,
    }
}

/// Mencatat pemakaian kunci dan memulihkan tanda batas bila permintaan berhasil.
pub async fn record_key_success(state: &AppState, key: &KeyEntry, total_tokens: i64) {
    let Some(id) = key.id else { return };
    let _ = sqlx::query(
        "UPDATE ai_api_keys
         SET usage_count = usage_count + 1,
             token_count = token_count + $2,
             last_used_at = now(),
             limit_reached = false,
             updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(total_tokens)
    .execute(&state.db)
    .await;
}

pub async fn mark_key_limit(state: &AppState, key: &KeyEntry) {
    let Some(id) = key.id else { return };
    let _ = sqlx::query(
        "UPDATE ai_api_keys SET limit_reached = true, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .execute(&state.db)
    .await;
    tracing::warn!(key_id = id, "kunci API ditandai mencapai batas kuota");
}
