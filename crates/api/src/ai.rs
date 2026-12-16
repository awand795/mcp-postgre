//! Pengelolaan penyedia AI, model, dan kunci API.
//!
//! Padanan `app/Http/Controllers/Admin/AiController.php` pada aplikasi lama:
//! penyedia bawaan tidak bisa dihapus, admin biasa hanya melihat kuncinya sendiri,
//! dan pemeriksaan kesehatan memanggil penyedia dengan permintaan sekecil mungkin.

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    auth::CurrentUser,
    error::AppError,
    state::AppState,
};

/// Penyedia bawaan yang tidak boleh dihapus.
const BUILT_IN_PROVIDERS: [&str; 5] = ["openai", "gemini", "claude", "google", "anthropic"];

#[derive(Debug, Serialize)]
pub struct KeyInfo {
    pub id: i64,
    pub provider_id: i64,
    pub key_name: String,
    pub added_by: Option<i64>,
    pub added_by_name: Option<String>,
    pub is_active: bool,
    pub limit_reached: bool,
    pub usage_count: i64,
    pub token_count: i64,
    pub last_used_at: Option<NaiveDateTime>,
    /// Hanya penanda bahwa nilainya tersimpan; isi kunci tidak pernah dikirim.
    pub has_key: bool,
}

#[derive(Debug, Serialize)]
pub struct ModelInfo {
    pub id: i64,
    pub provider_id: i64,
    pub model_name: String,
    pub display_name: String,
    pub is_active: bool,
}

#[derive(Debug, Serialize)]
pub struct ProviderInfo {
    pub id: i64,
    pub name: String,
    pub code: String,
    pub base_url: Option<String>,
    pub is_active: bool,
    pub is_built_in: bool,
    pub models: Vec<ModelInfo>,
    pub keys: Vec<KeyInfo>,
}

/// Daftar penyedia beserta model dan kuncinya, dalam urutan yang sama dengan
/// aplikasi lama (OpenAI, Gemini, Claude, Mistral lebih dulu).
pub async fn list_providers(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Json<Vec<ProviderInfo>>, AppError> {
    current.require_admin()?;

    let providers: Vec<(i64, String, String, Option<String>, bool)> = sqlx::query_as(
        "SELECT id, name, code, base_url, is_active FROM ai_providers
         ORDER BY CASE code
                    WHEN 'openai' THEN 1 WHEN 'gemini' THEN 2
                    WHEN 'claude' THEN 3 WHEN 'mistral' THEN 4 ELSE 5
                  END, name",
    )
    .fetch_all(&state.db)
    .await?;

    let models: Vec<(i64, i64, String, String, bool)> = sqlx::query_as(
        "SELECT id, provider_id, model_name, display_name, is_active
         FROM ai_models ORDER BY id",
    )
    .fetch_all(&state.db)
    .await?;

    // Admin biasa hanya melihat kunci yang ia tambahkan sendiri, sama seperti
    // penyaringan pada `AiController::index`.
    let keys: Vec<(i64, i64, String, Option<i64>, Option<String>, bool, bool, i64, i64, Option<NaiveDateTime>, bool)> =
        sqlx::query_as(
            "SELECT k.id, k.provider_id, k.key_name, k.added_by, u.name, k.is_active,
                    k.limit_reached, k.usage_count, k.token_count, k.last_used_at,
                    (k.api_key IS NOT NULL AND k.api_key <> '')
             FROM ai_api_keys k
             LEFT JOIN users u ON u.id = k.added_by
             WHERE ($1::bool OR k.added_by = $2)
             ORDER BY k.id",
        )
        .bind(current.is_super_admin)
        .bind(current.id)
        .fetch_all(&state.db)
        .await?;

    Ok(Json(
        providers
            .into_iter()
            .map(|(id, name, code, base_url, is_active)| ProviderInfo {
                id,
                name,
                code: code.clone(),
                base_url,
                is_active,
                is_built_in: BUILT_IN_PROVIDERS.contains(&code.to_lowercase().as_str()),
                models: models
                    .iter()
                    .filter(|(_, provider_id, ..)| *provider_id == id)
                    .map(|(model_id, provider_id, model_name, display_name, is_active)| ModelInfo {
                        id: *model_id,
                        provider_id: *provider_id,
                        model_name: model_name.clone(),
                        display_name: display_name.clone(),
                        is_active: *is_active,
                    })
                    .collect(),
                keys: keys
                    .iter()
                    .filter(|(_, provider_id, ..)| *provider_id == id)
                    .map(
                        |(
                            key_id,
                            provider_id,
                            key_name,
                            added_by,
                            added_by_name,
                            is_active,
                            limit_reached,
                            usage_count,
                            token_count,
                            last_used_at,
                            has_key,
                        )| KeyInfo {
                            id: *key_id,
                            provider_id: *provider_id,
                            key_name: key_name.clone(),
                            added_by: *added_by,
                            added_by_name: added_by_name.clone(),
                            is_active: *is_active,
                            limit_reached: *limit_reached,
                            usage_count: *usage_count,
                            token_count: *token_count,
                            last_used_at: *last_used_at,
                            has_key: *has_key,
                        },
                    )
                    .collect(),
            })
            .collect(),
    ))
}

#[derive(Debug, Deserialize)]
pub struct ProviderPayload {
    pub name: String,
    pub code: String,
    pub base_url: Option<String>,
}

/// Menambah penyedia baru. Hanya admin utama, dengan kode huruf kecil unik.
pub async fn create_provider(
    State(state): State<AppState>,
    current: CurrentUser,
    Json(payload): Json<ProviderPayload>,
) -> Result<Json<Value>, AppError> {
    current.require_super_admin()?;

    let name = payload.name.trim();
    let code = payload.code.trim().to_lowercase();

    if name.is_empty() {
        return Err(AppError::BadRequest("Nama penyedia wajib diisi.".into()));
    }
    if code.is_empty() || !code.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return Err(AppError::BadRequest(
            "Kode penyedia hanya boleh huruf kecil, angka, dan garis bawah.".into(),
        ));
    }

    let base_url = payload
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty());

    if let Some(url) = base_url {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err(AppError::BadRequest("Alamat dasar tidak valid.".into()));
        }
    }

    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM ai_providers WHERE code = $1")
        .bind(&code)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(AppError::Conflict("Kode penyedia sudah dipakai.".into()));
    }

    sqlx::query(
        "INSERT INTO ai_providers (name, code, base_url, is_active) VALUES ($1, $2, $3, true)",
    )
    .bind(name)
    .bind(&code)
    .bind(base_url)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({
        "success": true,
        "message": format!("Penyedia {name} berhasil ditambahkan."),
    })))
}

/// Menghapus penyedia beserta seluruh model dan kuncinya.
pub async fn delete_provider(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    current.require_super_admin()?;

    let row: Option<(String, String)> =
        sqlx::query_as("SELECT name, code FROM ai_providers WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let (name, code) = row.ok_or_else(|| AppError::NotFound("Penyedia tidak ditemukan.".into()))?;

    if BUILT_IN_PROVIDERS.contains(&code.to_lowercase().as_str()) {
        return Err(AppError::BadRequest(format!(
            "Penyedia bawaan ({name}) tidak bisa dihapus."
        )));
    }

    // Kunci dan model dihapus lebih dulu agar tidak ada data menggantung.
    sqlx::query("DELETE FROM ai_api_keys WHERE provider_id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM ai_models WHERE provider_id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM ai_providers WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(Json(json!({
        "success": true,
        "message": format!("Penyedia {name} beserta seluruh konfigurasinya berhasil dihapus."),
    })))
}

/// Menyalakan atau mematikan penyedia.
pub async fn toggle_provider(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    current.require_super_admin()?;

    let row: Option<(bool,)> = sqlx::query_as("SELECT is_active FROM ai_providers WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let (active,) = row.ok_or_else(|| AppError::NotFound("Penyedia tidak ditemukan.".into()))?;

    sqlx::query("UPDATE ai_providers SET is_active = $1, updated_at = now() WHERE id = $2")
        .bind(!active)
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(Json(json!({ "success": true, "is_active": !active })))
}

#[derive(Debug, Deserialize)]
pub struct ModelPayload {
    pub provider_id: i64,
    pub model_name: String,
    pub display_name: String,
}

pub async fn create_model(
    State(state): State<AppState>,
    current: CurrentUser,
    Json(payload): Json<ModelPayload>,
) -> Result<Json<Value>, AppError> {
    current.require_super_admin()?;

    let model_name = payload.model_name.trim();
    let display_name = payload.display_name.trim();

    if model_name.is_empty() || display_name.is_empty() {
        return Err(AppError::BadRequest(
            "Nama model dan label wajib diisi.".into(),
        ));
    }

    let provider: Option<(i64,)> = sqlx::query_as("SELECT id FROM ai_providers WHERE id = $1")
        .bind(payload.provider_id)
        .fetch_optional(&state.db)
        .await?;
    if provider.is_none() {
        return Err(AppError::NotFound("Penyedia tidak ditemukan.".into()));
    }

    sqlx::query(
        "INSERT INTO ai_models (provider_id, model_name, display_name, is_active)
         VALUES ($1, $2, $3, true)",
    )
    .bind(payload.provider_id)
    .bind(model_name)
    .bind(display_name)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({
        "success": true,
        "message": "Model AI berhasil ditambahkan.",
    })))
}

pub async fn delete_model(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    current.require_super_admin()?;

    // Pilihan pengguna atas model ini ikut dibersihkan.
    sqlx::query("DELETE FROM user_ai_models WHERE model_id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM ai_models WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(Json(json!({
        "success": true,
        "message": "Model AI berhasil dihapus.",
    })))
}

pub async fn toggle_model(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    current.require_super_admin()?;

    let row: Option<(bool,)> = sqlx::query_as("SELECT is_active FROM ai_models WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let (active,) = row.ok_or_else(|| AppError::NotFound("Model tidak ditemukan.".into()))?;

    sqlx::query("UPDATE ai_models SET is_active = $1, updated_at = now() WHERE id = $2")
        .bind(!active)
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(Json(json!({ "success": true, "is_active": !active })))
}

#[derive(Debug, Deserialize)]
pub struct KeyPayload {
    pub provider_id: i64,
    pub key_name: String,
    pub api_key: String,
}

pub async fn create_key(
    State(state): State<AppState>,
    current: CurrentUser,
    Json(payload): Json<KeyPayload>,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;

    let key_name = payload.key_name.trim();
    let api_key = payload.api_key.trim();

    if key_name.is_empty() || api_key.is_empty() {
        return Err(AppError::BadRequest(
            "Nama kunci dan nilai kunci wajib diisi.".into(),
        ));
    }

    let provider: Option<(i64,)> = sqlx::query_as("SELECT id FROM ai_providers WHERE id = $1")
        .bind(payload.provider_id)
        .fetch_optional(&state.db)
        .await?;
    if provider.is_none() {
        return Err(AppError::NotFound("Penyedia tidak ditemukan.".into()));
    }

    sqlx::query(
        "INSERT INTO ai_api_keys (added_by, provider_id, key_name, api_key, is_active)
         VALUES ($1, $2, $3, $4, true)",
    )
    .bind(current.id)
    .bind(payload.provider_id)
    .bind(key_name)
    .bind(api_key)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({
        "success": true,
        "message": "Kunci API berhasil ditambahkan.",
    })))
}

#[derive(Debug, Deserialize)]
pub struct UpdateKeyPayload {
    pub key_name: Option<String>,
    pub api_key: Option<String>,
    pub is_active: Option<bool>,
}

pub async fn update_key(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateKeyPayload>,
) -> Result<Json<Value>, AppError> {
    ensure_key_owner(&state, &current, id).await?;

    if let Some(name) = payload.key_name.as_deref() {
        let name = name.trim();
        if name.is_empty() {
            return Err(AppError::BadRequest("Nama kunci wajib diisi.".into()));
        }
        sqlx::query("UPDATE ai_api_keys SET key_name = $1, updated_at = now() WHERE id = $2")
            .bind(name)
            .bind(id)
            .execute(&state.db)
            .await?;
    }

    // Nilai kunci hanya ditimpa bila diisi, sama seperti aplikasi lama.
    if let Some(api_key) = payload.api_key.as_deref().map(str::trim) {
        if !api_key.is_empty() {
            sqlx::query("UPDATE ai_api_keys SET api_key = $1, updated_at = now() WHERE id = $2")
                .bind(api_key)
                .bind(id)
                .execute(&state.db)
                .await?;
        }
    }

    if let Some(active) = payload.is_active {
        sqlx::query("UPDATE ai_api_keys SET is_active = $1, updated_at = now() WHERE id = $2")
            .bind(active)
            .bind(id)
            .execute(&state.db)
            .await?;
    }

    Ok(Json(json!({
        "success": true,
        "message": "Kunci API berhasil diperbarui.",
    })))
}

pub async fn delete_key(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    ensure_key_owner(&state, &current, id).await?;

    sqlx::query("DELETE FROM user_ai_keys WHERE api_key_id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM ai_api_keys WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(Json(json!({
        "success": true,
        "message": "Kunci API berhasil dihapus.",
    })))
}

/// Admin biasa hanya boleh mengubah kunci yang ia tambahkan sendiri.
async fn ensure_key_owner(
    state: &AppState,
    current: &CurrentUser,
    id: i64,
) -> Result<(), AppError> {
    if current.is_super_admin {
        return Ok(());
    }

    let row: Option<(Option<i64>,)> =
        sqlx::query_as("SELECT added_by FROM ai_api_keys WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let (added_by,) = row.ok_or_else(|| AppError::NotFound("Kunci API tidak ditemukan.".into()))?;

    if added_by == Some(current.id) {
        Ok(())
    } else {
        Err(AppError::Forbidden(
            "Kunci ini bukan milik Anda.".into(),
        ))
    }
}

/// Membersihkan tanda batas pemakaian pada kunci.
pub async fn reset_key_limit(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    ensure_key_owner(&state, &current, id).await?;

    sqlx::query("UPDATE ai_api_keys SET limit_reached = false, updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(Json(json!({
        "success": true,
        "message": "Batas kunci API berhasil diatur ulang.",
    })))
}

/// Status terbaru semua kunci, untuk pembaruan berkala pada halaman pengaturan.
pub async fn poll_key_status(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;

    let rows: Vec<(i64, i64, String, bool, bool, i64, i64, Option<NaiveDateTime>)> =
        sqlx::query_as(
            "SELECT id, provider_id, key_name, is_active, limit_reached, token_count,
                    usage_count, last_used_at
             FROM ai_api_keys
             WHERE ($1::bool OR added_by = $2)
             ORDER BY id",
        )
        .bind(current.is_super_admin)
        .bind(current.id)
        .fetch_all(&state.db)
        .await?;

    let mut keys = serde_json::Map::new();
    let mut total_limit = 0i64;

    for (id, provider_id, key_name, is_active, limit_reached, token_count, usage_count, last_used) in
        rows
    {
        if limit_reached {
            total_limit += 1;
        }
        keys.insert(
            id.to_string(),
            json!({
                "id": id,
                "provider_id": provider_id,
                "key_name": key_name,
                "is_active": is_active,
                "limit_reached": limit_reached,
                "token_count": token_count,
                "usage_count": usage_count,
                "last_used_at": last_used.map(|value| value.to_string()),
            }),
        );
    }

    Ok(Json(json!({ "keys": keys, "total_limit": total_limit })))
}

#[derive(Debug, Deserialize)]
pub struct HealthCheckQuery {
    pub model: Option<String>,
}

/// Memeriksa satu kunci dengan permintaan sesingkat mungkin ke penyedianya.
/// Hasilnya juga menyesuaikan tanda batas pemakaian, sama seperti aplikasi lama.
pub async fn health_check(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
    axum::extract::Query(query): axum::extract::Query<HealthCheckQuery>,
) -> Result<Json<Value>, AppError> {
    ensure_key_owner(&state, &current, id).await?;

    let row: Option<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT p.code, p.base_url, k.api_key
         FROM ai_api_keys k JOIN ai_providers p ON p.id = k.provider_id
         WHERE k.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let (code, base_url, api_key) =
        row.ok_or_else(|| AppError::NotFound("Kunci API tidak ditemukan.".into()))?;

    let started = std::time::Instant::now();
    let outcome = probe_provider(&state, &code, base_url.as_deref(), &api_key, query.model.as_deref(), id)
        .await?;
    let latency = started.elapsed().as_millis() as i64;

    let status = outcome.status.clone();
    if status == "ok" || status == "warning" {
        sqlx::query("UPDATE ai_api_keys SET limit_reached = false WHERE id = $1 AND limit_reached = true")
            .bind(id)
            .execute(&state.db)
            .await?;
    } else if status == "rate_limited" {
        sqlx::query("UPDATE ai_api_keys SET limit_reached = true WHERE id = $1 AND limit_reached = false")
            .bind(id)
            .execute(&state.db)
            .await?;
    }

    sqlx::query("UPDATE ai_api_keys SET last_used_at = now() WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(Json(json!({
        "status": outcome.status,
        "message": outcome.message,
        "http_status": outcome.http_status,
        "latency_ms": latency,
        "info": outcome.info,
        "error_detail": outcome.error_detail,
    })))
}

struct ProbeOutcome {
    status: String,
    message: String,
    http_status: i64,
    info: serde_json::Map<String, Value>,
    error_detail: Option<String>,
}

/// Memilih model aktif pertama milik penyedia sebagai bahan uji.
async fn first_active_model(state: &AppState, key_id: i64) -> Option<String> {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT m.model_name
         FROM ai_models m JOIN ai_api_keys k ON k.provider_id = m.provider_id
         WHERE k.id = $1 AND m.is_active = true
         ORDER BY m.id LIMIT 1",
    )
    .bind(key_id)
    .fetch_optional(&state.db)
    .await
    .ok()?;
    row.map(|(name,)| name)
}

/// Menentukan status dari kode HTTP, sama seperti `buildResult` pada aplikasi lama.
fn classify(http_status: i64, body: &Value) -> (String, String) {
    let lowered = body.to_string().to_lowercase();
    match http_status {
        200 | 201 => ("ok".into(), "Kunci API valid dan berfungsi normal.".into()),
        429 => ("rate_limited".into(), "Batas pemakaian atau kuota habis.".into()),
        401 => ("invalid".into(), "Kunci API tidak valid atau sudah kedaluwarsa.".into()),
        403 => ("forbidden".into(), "Akses ditolak. Periksa izin atau tagihan.".into()),
        400 => {
            if lowered.contains("credit") || lowered.contains("billing") || lowered.contains("quota") {
                ("rate_limited".into(), "Kredit habis atau tagihan bermasalah.".into())
            } else {
                ("warning".into(), "Jawaban tak terduga, kunci mungkin masih berlaku.".into())
            }
        }
        status if status >= 500 => (
            "server_error".into(),
            format!("Layanan penyedia sedang bermasalah (HTTP {status})."),
        ),
        status => ("warning".into(), format!("Kode HTTP {status} tidak dikenali.")),
    }
}

fn extract_error(body: &Value) -> Option<String> {
    body.get("error")
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
        .or_else(|| body.get("message").and_then(Value::as_str))
        .map(str::to_string)
}

/// Memanggil penyedia dengan satu kata masukan. Tiap penyedia punya bentuk
/// permintaan sendiri, mengikuti cabang pada `AiController::healthCheck`.
async fn probe_provider(
    state: &AppState,
    code: &str,
    base_url: Option<&str>,
    api_key: &str,
    requested_model: Option<&str>,
    key_id: i64,
) -> Result<ProbeOutcome, AppError> {
    let code = code.to_lowercase();
    let base = base_url.unwrap_or("").trim_end_matches('/').to_string();

    let default_model = match code.as_str() {
        "openai" => "gpt-4o-mini",
        "claude" => "claude-haiku-4-5-20251001",
        "mistral" => "mistral-small-latest",
        "groq" => "llama3-8b-8192",
        _ => "",
    };

    let model = match requested_model {
        Some(value) if !value.trim().is_empty() => value.trim().to_string(),
        _ => first_active_model(state, key_id)
            .await
            .unwrap_or_else(|| default_model.to_string()),
    };

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|err| AppError::Internal(err.to_string()))?;

    let mut info = serde_json::Map::new();
    if !model.is_empty() {
        info.insert("Model diuji".into(), json!(model));
    }

    // Setiap cabang mengembalikan kode HTTP dan isi jawaban penyedia.
    let (http_status, body, headers) = match code.as_str() {
        "openai" => {
            let response = client
                .post("https://api.openai.com/v1/chat/completions")
                .bearer_auth(api_key)
                .json(&json!({
                    "model": model,
                    "max_tokens": 1,
                    "messages": [{"role": "user", "content": "hi"}],
                }))
                .send()
                .await;
            read_response(response).await?
        }
        "claude" => {
            let response = client
                .post("https://api.anthropic.com/v1/messages")
                .header("x-api-key", api_key)
                .header("anthropic-version", "2023-06-01")
                .json(&json!({
                    "model": model,
                    "max_tokens": 1,
                    "messages": [{"role": "user", "content": "hi"}],
                }))
                .send()
                .await;
            read_response(response).await?
        }
        "gemini" => {
            let response = client
                .post(format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={api_key}"
                ))
                .json(&json!({
                    "contents": [{"parts": [{"text": "hi"}], "role": "user"}],
                    "generationConfig": {"maxOutputTokens": 1},
                }))
                .send()
                .await;
            read_response(response).await?
        }
        "mistral" => {
            let response = client
                .post("https://api.mistral.ai/v1/chat/completions")
                .bearer_auth(api_key)
                .json(&json!({
                    "model": model,
                    "max_tokens": 1,
                    "messages": [{"role": "user", "content": "hi"}],
                }))
                .send()
                .await;
            read_response(response).await?
        }
        "groq" => {
            let root = if base.contains("groq") {
                base.clone()
            } else {
                "https://api.groq.com/openai/v1".to_string()
            };
            let response = client
                .post(format!("{root}/chat/completions"))
                .bearer_auth(api_key)
                .json(&json!({
                    "model": model,
                    "max_tokens": 1,
                    "messages": [{"role": "user", "content": "hi"}],
                }))
                .send()
                .await;
            read_response(response).await?
        }
        "openrouter" => {
            let response = client
                .get("https://openrouter.ai/api/v1/auth/key")
                .bearer_auth(api_key)
                .send()
                .await;
            let (status, body, headers) = read_response(response).await?;
            if let Some(data) = body.get("data") {
                for label in ["label", "usage", "limit", "is_free_tier"] {
                    if let Some(value) = data.get(label) {
                        if !value.is_null() {
                            info.insert(label.into(), value.clone());
                        }
                    }
                }
            }
            (status, body, headers)
        }
        "deepseek" => {
            let response = client
                .get("https://api.deepseek.com/user/balance")
                .bearer_auth(api_key)
                .send()
                .await;
            let (status, body, headers) = read_response(response).await?;
            if let Some(balance) = body
                .get("balance_infos")
                .and_then(Value::as_array)
                .and_then(|items| items.first())
            {
                for label in ["currency", "total_balance", "granted_balance", "topped_up_balance"] {
                    if let Some(value) = balance.get(label) {
                        info.insert(label.into(), value.clone());
                    }
                }
            }
            (status, body, headers)
        }
        _ => {
            if base.is_empty() {
                return Ok(ProbeOutcome {
                    status: "error".into(),
                    message: "Alamat dasar penyedia belum diisi.".into(),
                    http_status: 0,
                    info,
                    error_detail: None,
                });
            }
            let response = client
                .post(format!("{base}/chat/completions"))
                .bearer_auth(api_key)
                .json(&json!({
                    "model": if model.is_empty() { "gpt-3.5-turbo" } else { model.as_str() },
                    "max_tokens": 1,
                    "messages": [{"role": "user", "content": "hi"}],
                }))
                .send()
                .await;
            read_response(response).await?
        }
    };

    // Header batas pemakaian yang dikirim penyedia ikut ditampilkan.
    for (name, value) in headers {
        let lowered = name.to_lowercase();
        if lowered.starts_with("x-ratelimit")
            || lowered.starts_with("ratelimit")
            || lowered == "retry-after"
        {
            info.insert(name, json!(value));
        }
    }

    let (status, message) = classify(http_status, &body);
    Ok(ProbeOutcome {
        status,
        message,
        http_status,
        info,
        error_detail: extract_error(&body),
    })
}

/// Membaca jawaban HTTP menjadi kode, isi JSON, dan daftar header.
#[allow(clippy::type_complexity)]
async fn read_response(
    response: Result<reqwest::Response, reqwest::Error>,
) -> Result<(i64, Value, Vec<(String, String)>), AppError> {
    let response = response.map_err(|err| {
        AppError::Internal(format!("Tidak bisa menghubungi penyedia: {err}"))
    })?;

    let status = response.status().as_u16() as i64;
    let headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|text| (name.as_str().to_string(), text.to_string()))
        })
        .collect();

    let body: Value = response.json().await.unwrap_or(Value::Null);

    Ok((status, body, headers))
}
