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
    let header = parts.headers.get(axum::http::header::AUTHORIZATION)?;
    let raw = header.to_str().ok()?;
    raw.strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))
        .map(|s| s.trim().to_string())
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
