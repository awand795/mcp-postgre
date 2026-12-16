use axum::{extract::FromRequestParts, http::request::Parts};
use bcrypt::{hash, verify, DEFAULT_COST};
use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};

use crate::{error::AppError, state::AppState};

/// Baris hasil login: id, nama, email, hash sandi, admin, super admin, nama peran, id peran.
/// `users.role` bertipe `integer`, jadi dibaca sebagai `i32`.
type LoginRow = (
    i64,
    String,
    String,
    String,
    bool,
    bool,
    Option<String>,
    Option<i32>,
);

/// Identitas pengguna pada setiap permintaan: id, nama, email, admin, super admin,
/// nama peran, id peran, dan waktu terakhir terlihat.
type IdentityRow = (
    i64,
    String,
    String,
    bool,
    bool,
    Option<String>,
    Option<i32>,
    Option<chrono::NaiveDateTime>,
);

/// Selang pembaruan waktu terlihat. Aplikasi lama memperbarui lewat middleware pada
/// setiap permintaan; di sini pembaruan ditahan satu menit agar tidak menulis terus.
/// Pengguna dianggap online bila terlihat dalam lima menit terakhir, sama seperti
/// `User::isOnline()` pada aplikasi lama.
const SEEN_REFRESH_SECONDS: i64 = 60;

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: i64,
    pub email: String,
    pub is_admin: bool,
    pub is_super_admin: bool,
    pub role: Option<String>,
    pub exp: i64,
    pub iat: i64,
}

#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub id: i64,
    pub email: String,
    pub name: String,
    pub is_admin: bool,
    pub is_super_admin: bool,
    pub role: Option<String>,
    /// Id peran, dipakai untuk membaca izin tabel pada `role_permissions`.
    pub role_id: Option<i32>,
}

impl CurrentUser {
    pub fn require_admin(&self) -> Result<(), AppError> {
        if self.is_admin || self.is_super_admin {
            Ok(())
        } else {
            Err(AppError::Forbidden(
                "Halaman ini hanya untuk administrator.".into(),
            ))
        }
    }

    /// Hanya admin utama yang boleh mengelola administrator lain.
    #[allow(dead_code)] // dipakai endpoint pengelolaan AI pada langkah berikutnya
    pub fn require_super_admin(&self) -> Result<(), AppError> {
        if self.is_super_admin {
            Ok(())
        } else {
            Err(AppError::Forbidden(
                "Tindakan ini hanya untuk admin utama.".into(),
            ))
        }
    }
}

pub fn hash_password(plain: &str) -> Result<String, AppError> {
    hash(plain, DEFAULT_COST).map_err(|e| AppError::internal(format!("bcrypt hash: {e}")))
}

pub fn verify_password(plain: &str, stored: &str) -> bool {
    verify(plain, stored).unwrap_or(false)
}

pub fn issue_token(state: &AppState, user: &CurrentUser, hours: i64) -> Result<String, AppError> {
    let now = Utc::now();
    let claims = Claims {
        sub: user.id,
        email: user.email.clone(),
        is_admin: user.is_admin,
        is_super_admin: user.is_super_admin,
        role: user.role.clone(),
        iat: now.timestamp(),
        exp: (now + Duration::hours(hours)).timestamp(),
    };

    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(state.config.jwt_secret.as_bytes()),
    )
    .map_err(|e| AppError::internal(format!("jwt encode: {e}")))
}

fn parse_bearer(parts: &Parts) -> Option<String> {
    if let Some(header) = parts.headers.get(axum::http::header::AUTHORIZATION) {
        if let Ok(raw) = header.to_str() {
            if let Some(token) = raw
                .strip_prefix("Bearer ")
                .or_else(|| raw.strip_prefix("bearer "))
            {
                return Some(token.trim().to_string());
            }
        }
    }
    // Mode iframe mengirim token lewat query ?token=, sama seperti aplikasi lama.
    parts.uri.query().and_then(|query| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(key, _)| *key == "token")
            .map(|(_, value)| value.to_string())
            .filter(|value| !value.is_empty())
    })
}

fn decode_token(state: &AppState, token: &str) -> Result<Claims, AppError> {
    let data = decode::<Claims>(
        token,
        &DecodingKey::from_secret(state.config.jwt_secret.as_bytes()),
        &Validation::default(),
    )
    .map_err(|_| AppError::Unauthorized("Sesi sudah berakhir. Silakan masuk lagi.".into()))?;

    Ok(data.claims)
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = parse_bearer(parts)
            .ok_or_else(|| AppError::Unauthorized("Silakan masuk untuk melanjutkan.".into()))?;

        let claims = decode_token(state, &token)?;

        let row: Option<IdentityRow> = sqlx::query_as(
                "SELECT u.id, u.name, u.email, u.is_admin, u.is_super_admin, r.name, u.role,
                        u.last_seen_at
             FROM users u
             LEFT JOIN roles r ON r.id = u.role
             WHERE u.id = $1",
            )
            .bind(claims.sub)
            .fetch_optional(&state.db)
            .await?;

        let (id, name, email, is_admin, is_super_admin, role, role_id, last_seen_at) =
            row.ok_or_else(|| AppError::Unauthorized("Akun tidak ditemukan.".into()))?;

        // Mencatat aktivitas, setara middleware `TrackUserOnline` pada aplikasi lama.
        // Kegagalan pencatatan tidak boleh menggagalkan permintaan pengguna.
        let stale = last_seen_at.is_none_or(|seen| {
            chrono::Utc::now().naive_utc() - seen > chrono::Duration::seconds(SEEN_REFRESH_SECONDS)
        });
        if stale {
            let _ = sqlx::query("UPDATE users SET last_seen_at = now() WHERE id = $1")
                .bind(id)
                .execute(&state.db)
                .await;
        }

        Ok(CurrentUser {
            id,
            name,
            email,
            is_admin,
            is_super_admin,
            role,
            role_id,
        })
    }
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct SessionUser {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub is_admin: bool,
    pub is_super_admin: bool,
    pub role: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub token: String,
    pub user: SessionUser,
}

pub async fn login(
    axum::extract::State(state): axum::extract::State<AppState>,
    axum::Json(payload): axum::Json<LoginRequest>,
) -> Result<axum::Json<LoginResponse>, AppError> {
    let email = payload.email.trim().to_lowercase();
    if email.is_empty() || payload.password.is_empty() {
        return Err(AppError::BadRequest(
            "Email dan password wajib diisi.".into(),
        ));
    }

    let row: Option<LoginRow> = sqlx::query_as(
        "SELECT u.id, u.name, u.email, u.password, u.is_admin, u.is_super_admin, r.name, u.role
         FROM users u
         LEFT JOIN roles r ON r.id = u.role
         WHERE lower(u.email) = $1",
    )
    .bind(&email)
    .fetch_optional(&state.db)
    .await?;

    let (id, name, email, password_hash, is_admin, is_super_admin, role, role_id) =
        row.ok_or_else(|| AppError::Unauthorized("Email atau password salah.".into()))?;

    if !verify_password(&payload.password, &password_hash) {
        return Err(AppError::Unauthorized("Email atau password salah.".into()));
    }

    let user = CurrentUser {
        id,
        email: email.clone(),
        name: name.clone(),
        is_admin,
        is_super_admin,
        role: role.clone(),
        role_id,
    };

    let token = issue_token(&state, &user, state.config.jwt_ttl_hours)?;

    let _ = sqlx::query("UPDATE users SET last_seen_at = now() WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await;

    Ok(axum::Json(LoginResponse {
        token,
        user: SessionUser {
            id,
            name,
            email,
            is_admin,
            is_super_admin,
            role,
        },
    }))
}

pub async fn me(user: CurrentUser) -> axum::Json<SessionUser> {
    axum::Json(SessionUser {
        id: user.id,
        name: user.name,
        email: user.email,
        is_admin: user.is_admin,
        is_super_admin: user.is_super_admin,
        role: user.role,
    })
}

/// Token MCP disimpan sebagai hash SHA-256, bukan plaintext: nilai mentah hanya
/// ditampilkan sekali saat dibuat. Bentuknya 64 karakter heksadesimal, sama seperti
/// `bin2hex(random_bytes(32))` pada aplikasi lama.
pub fn new_api_token() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn hash_api_token(raw: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(raw.as_bytes());
    hex::encode(digest)
}

/// Membuat hash bcrypt untuk seed administrator lewat CLI:
/// `cargo run -p darkoai-api -- hash-password 'rahasia'`
pub fn hash_for_seed(plain: &str) -> String {
    hash(plain, DEFAULT_COST).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Keluar
// ---------------------------------------------------------------------------

pub async fn logout() -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({ "success": true }))
}

// ---------------------------------------------------------------------------
// Pembatas laju sederhana di memori
// ---------------------------------------------------------------------------

fn client_ip(headers: &axum::http::HeaderMap) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "local".to_string())
}

/// Mengembalikan sisa detik bila kunci sudah mencapai batas dalam jendela waktu.
async fn rate_blocked(state: &AppState, key: &str, limit: u32, window_secs: u64) -> Option<u64> {
    let now = std::time::Instant::now();
    let map = state.rate_limits.lock().await;
    let (count, start) = map.get(key).copied().unwrap_or((0, now));
    if now.duration_since(start).as_secs() >= window_secs {
        return None;
    }
    if count >= limit {
        Some(window_secs.saturating_sub(now.duration_since(start).as_secs()))
    } else {
        None
    }
}

async fn rate_hit(state: &AppState, key: &str, window_secs: u64) {
    let now = std::time::Instant::now();
    let mut map = state.rate_limits.lock().await;
    let entry = map.entry(key.to_string()).or_insert((0, now));
    if now.duration_since(entry.1).as_secs() >= window_secs {
        *entry = (1, now);
    } else {
        entry.0 += 1;
    }
}

// ---------------------------------------------------------------------------
// Lupa kata sandi lewat OTP
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct ForgotPasswordRequest {
    pub email: String,
}

pub async fn forgot_password(
    axum::extract::State(state): axum::extract::State<AppState>,
    headers: axum::http::HeaderMap,
    axum::Json(payload): axum::Json<ForgotPasswordRequest>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    let email = payload.email.trim().to_lowercase();
    if !email.contains('@') {
        return Err(AppError::BadRequest("Format email tidak valid.".into()));
    }

    let exists: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM users WHERE lower(email) = $1")
            .bind(&email)
            .fetch_optional(&state.db)
            .await?;
    if exists.is_none() {
        return Err(AppError::BadRequest("Email tidak terdaftar.".into()));
    }

    let hard_key = format!("otp_hard:{email}");
    if let Some(seconds) = rate_blocked(&state, &hard_key, 3, 24 * 3600).await {
        let hours = (seconds + 3599) / 3600;
        return Err(AppError::BadRequest(format!(
            "Batas permintaan OTP tercapai. Coba lagi dalam {hours} jam."
        )));
    }

    let throttle_key = format!("otp_throttle:{}|{}", email, client_ip(&headers));
    if let Some(seconds) = rate_blocked(&state, &throttle_key, 1, 60).await {
        return Err(AppError::BadRequest(format!(
            "Silakan tunggu {seconds} detik sebelum meminta OTP baru."
        )));
    }
    rate_hit(&state, &throttle_key, 60).await;
    rate_hit(&state, &hard_key, 24 * 3600).await;

    use rand::Rng;
    let otp = format!("{:06}", rand::rng().random_range(0..=999_999));
    let hashed = hash_password(&otp)?;

    sqlx::query(
        "INSERT INTO password_reset_tokens (email, token, created_at)
         VALUES ($1, $2, now())
         ON CONFLICT (email) DO UPDATE SET token = EXCLUDED.token, created_at = now()",
    )
    .bind(&email)
    .bind(&hashed)
    .execute(&state.db)
    .await?;

    crate::mail::send_otp(&state.config, &email, &otp).await?;

    Ok(axum::Json(serde_json::json!({ "success": true })))
}

#[derive(Debug, Deserialize)]
pub struct VerifyOtpRequest {
    pub email: String,
    pub otp: String,
}

async fn check_reset_token(state: &AppState, email: &str, otp: &str) -> Result<(), AppError> {
    let row: Option<(String, Option<chrono::NaiveDateTime>)> = sqlx::query_as(
        "SELECT token, created_at FROM password_reset_tokens WHERE lower(email) = $1",
    )
    .bind(email)
    .fetch_optional(&state.db)
    .await?;

    let (token, created_at) =
        row.ok_or_else(|| AppError::BadRequest("OTP tidak ditemukan atau sudah kadaluarsa.".into()))?;

    if !verify_password(otp, &token) {
        return Err(AppError::BadRequest("OTP salah.".into()));
    }

    let expired = created_at
        .map(|created| {
            chrono::Utc::now().naive_utc() - created > chrono::Duration::minutes(15)
        })
        .unwrap_or(true);
    if expired {
        sqlx::query("DELETE FROM password_reset_tokens WHERE lower(email) = $1")
            .bind(email)
            .execute(&state.db)
            .await?;
        return Err(AppError::BadRequest(
            "OTP sudah kadaluarsa. Silakan minta ulang.".into(),
        ));
    }

    Ok(())
}

pub async fn verify_otp(
    axum::extract::State(state): axum::extract::State<AppState>,
    headers: axum::http::HeaderMap,
    axum::Json(payload): axum::Json<VerifyOtpRequest>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    let email = payload.email.trim().to_lowercase();
    let otp = payload.otp.trim().to_string();
    if otp.len() != 6 || !otp.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::BadRequest("OTP harus 6 angka.".into()));
    }

    let key = format!("verify_otp:{}", client_ip(&headers));
    if let Some(seconds) = rate_blocked(&state, &key, 5, 60).await {
        return Err(AppError::BadRequest(format!(
            "Terlalu banyak percobaan. Silakan coba lagi dalam {seconds} detik."
        )));
    }
    rate_hit(&state, &key, 60).await;

    check_reset_token(&state, &email, &otp).await?;
    Ok(axum::Json(serde_json::json!({ "success": true })))
}

#[derive(Debug, Deserialize)]
pub struct ResetPasswordRequest {
    pub email: String,
    pub otp: String,
    pub password: String,
    pub password_confirmation: String,
}

pub async fn reset_password(
    axum::extract::State(state): axum::extract::State<AppState>,
    axum::Json(payload): axum::Json<ResetPasswordRequest>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    let email = payload.email.trim().to_lowercase();
    let otp = payload.otp.trim().to_string();

    if payload.password.len() < 8 {
        return Err(AppError::BadRequest(
            "Kata sandi minimal 8 karakter.".into(),
        ));
    }
    if payload.password != payload.password_confirmation {
        return Err(AppError::BadRequest(
            "Konfirmasi kata sandi tidak sama.".into(),
        ));
    }

    check_reset_token(&state, &email, &otp).await?;

    let hashed = hash_password(&payload.password)?;
    let updated = sqlx::query("UPDATE users SET password = $2 WHERE lower(email) = $1")
        .bind(&email)
        .bind(&hashed)
        .execute(&state.db)
        .await?;
    if updated.rows_affected() == 0 {
        return Err(AppError::BadRequest("Email tidak terdaftar.".into()));
    }

    sqlx::query("DELETE FROM password_reset_tokens WHERE lower(email) = $1")
        .bind(&email)
        .execute(&state.db)
        .await?;

    Ok(axum::Json(serde_json::json!({ "success": true })))
}

// ---------------------------------------------------------------------------
// SSO dari ERP
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct SsoTokenRequest {
    pub email: String,
    pub name: String,
    #[serde(default)]
    pub erp_user_id: Option<String>,
}

pub async fn sso_generate_token(
    axum::extract::State(state): axum::extract::State<AppState>,
    headers: axum::http::HeaderMap,
    axum::Json(payload): axum::Json<SsoTokenRequest>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    let expected = state.config.sso_api_key.as_deref().ok_or_else(|| {
        AppError::Unauthorized("SSO belum dikonfigurasi.".into())
    })?;
    let provided = headers
        .get("x-sso-key")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            headers
                .get(axum::http::header::AUTHORIZATION)
                .and_then(|value| value.to_str().ok())
                .and_then(|raw| raw.strip_prefix("Bearer ")
                    .or_else(|| raw.strip_prefix("bearer ")))
                .map(str::trim)
        });
    if provided != Some(expected) {
        return Err(AppError::Unauthorized("Unauthorized SSO Handshake".into()));
    }

    let email = payload.email.trim().to_lowercase();
    if !email.contains('@') {
        return Err(AppError::BadRequest("Format email tidak valid.".into()));
    }
    let name = payload.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("Nama wajib diisi.".into()));
    }
    let erp_user_id = payload
        .erp_user_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    let existing: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM users WHERE lower(email) = $1")
            .bind(&email)
            .fetch_optional(&state.db)
            .await?;

    let user_id = match existing {
        Some((id,)) => {
            sqlx::query(
                "UPDATE users
                 SET name = $2, erp_user_id = COALESCE($3, erp_user_id), updated_at = now()
                 WHERE id = $1",
            )
            .bind(id)
            .bind(name)
            .bind(erp_user_id)
            .execute(&state.db)
            .await?;
            id
        }
        None => {
            let random = new_api_token();
            let hashed = hash_password(&random)?;
            let (id,): (i64,) = sqlx::query_as(
                "INSERT INTO users
                   (name, email, erp_user_id, password, role, is_admin, is_super_admin,
                    analysis_scope_limited, max_tokens, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, NULL, false, false, true, 4096, now(), now())
                 RETURNING id",
            )
            .bind(name)
            .bind(&email)
            .bind(erp_user_id)
            .bind(&hashed)
            .fetch_one(&state.db)
            .await?;
            tracing::info!(email = %email, "pengguna SSO baru terdaftar (menunggu persetujuan admin)");
            id
        }
    };

    use rand::Rng;
    let token: String = rand::rng()
        .sample_iter(&rand::distr::Alphanumeric)
        .take(64)
        .map(char::from)
        .collect();
    let ott = format!("ott_{token}");
    state
        .sso_tokens
        .lock()
        .await
        .insert(ott.clone(), (user_id, std::time::Instant::now()));

    let host = headers
        .get(axum::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("localhost");
    let login_url = format!("http://{host}/auth/sso?token={ott}");

    Ok(axum::Json(serde_json::json!({
        "token": ott,
        "expires_in": 60,
        "login_url": login_url,
    })))
}

#[derive(Debug, Deserialize)]
pub struct SsoLoginQuery {
    pub token: String,
}

/// Menukar token SSO sekali pakai dengan token sesi JWT.
pub async fn sso_login(
    axum::extract::State(state): axum::extract::State<AppState>,
    axum::extract::Query(query): axum::extract::Query<SsoLoginQuery>,
) -> Result<axum::Json<LoginResponse>, AppError> {
    let entry = state.sso_tokens.lock().await.remove(&query.token);
    let Some((user_id, created)) = entry else {
        return Err(AppError::Unauthorized(
            "SSO Token sudah kadaluarsa atau tidak valid. Silakan muat ulang halaman ERP."
                .into(),
        ));
    };
    if created.elapsed().as_secs() > 60 {
        return Err(AppError::Unauthorized(
            "SSO Token sudah kadaluarsa atau tidak valid. Silakan muat ulang halaman ERP."
                .into(),
        ));
    }

    let row: Option<LoginRow> = sqlx::query_as(
        "SELECT u.id, u.name, u.email, u.password, u.is_admin, u.is_super_admin, r.name, u.role
         FROM users u
         LEFT JOIN roles r ON r.id = u.role
         WHERE u.id = $1",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;
    let (id, name, email, _password, is_admin, is_super_admin, role, role_id) =
        row.ok_or_else(|| AppError::Unauthorized("User tidak ditemukan.".into()))?;

    let current = CurrentUser {
        id,
        email: email.clone(),
        name: name.clone(),
        is_admin,
        is_super_admin,
        role: role.clone(),
        role_id,
    };
    let token = issue_token(&state, &current, state.config.jwt_ttl_hours)?;

    let _ = sqlx::query("UPDATE users SET last_seen_at = now() WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await;

    Ok(axum::Json(LoginResponse {
        token,
        user: SessionUser {
            id,
            name,
            email,
            is_admin,
            is_super_admin,
            role,
        },
    }))
}

pub async fn sso_check(
    user: CurrentUser,
) -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "valid": true,
        "user": { "name": user.name, "email": user.email }
    }))
}
