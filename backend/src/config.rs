use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub database_schema: Option<String>,
    pub jwt_secret: String,
    pub jwt_ttl_hours: i64,
    pub bind_addr: String,
    pub cors_origin: String,
    pub static_dir: String,
    pub ai_base_url: String,
    pub ai_model: String,
    pub ai_api_key: Option<String>,
    pub max_rows: i64,
    pub max_agent_steps: usize,
    /// `APP_KEY` Laravel. Dipakai untuk mendekripsi kredensial di `database_connections`.
    pub app_key: Option<String>,
    /// Kunci handshake SSO dari backend ERP.
    pub sso_api_key: Option<String>,
    /// Pengaturan SMTP untuk email OTP reset kata sandi.
    pub mail_mailer: String,
    pub mail_scheme: String,
    pub mail_host: String,
    pub mail_port: u16,
    pub mail_username: String,
    pub mail_password: String,
    pub mail_encryption: String,
    pub mail_from_address: String,
    pub mail_from_name: String,
    /// Alamat layanan panduan ERP dan kredensialnya (opsional).
    pub erp_guidance_url: Option<String>,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let database_url = match env::var("DATABASE_URL") {
            Ok(url) if !url.trim().is_empty() => url,
            // Memudahkan transisi dari Laravel: pakai kredensial DB_* yang sudah ada.
            _ => build_database_url()?,
        };

        let database_schema = env::var("DATABASE_SCHEMA")
            .ok()
            .or_else(|| env::var("DB_SCHEMA").ok())
            .filter(|s| !s.trim().is_empty());

        if let Some(schema) = &database_schema {
            let valid = !schema.is_empty()
                && schema
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_');
            if !valid {
                anyhow::bail!(
                    "DATABASE_SCHEMA hanya boleh berisi huruf, angka, dan underscore: {schema}"
                );
            }
        }

        let jwt_secret = env::var("JWT_SECRET")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| env::var("APP_KEY").ok().filter(|s| !s.trim().is_empty()))
            .unwrap_or_else(|| {
                tracing::warn!(
                    "JWT_SECRET dan APP_KEY tidak diset, memakai secret sementara. Set di produksi."
                );
                "dev-only-insecure-secret-change-me".to_string()
            });

        Ok(Self {
            database_url,
            database_schema,
            jwt_secret,
            jwt_ttl_hours: env::var("JWT_TTL_HOURS")
                .ok()
                .and_then(|v| v.parse().ok())
                .filter(|h: &i64| *h > 0 && *h <= 720)
                .unwrap_or(12),
            bind_addr: env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".into()),
            cors_origin: env::var("CORS_ORIGIN").unwrap_or_else(|_| "http://localhost:5173".into()),
            static_dir: env::var("STATIC_DIR").unwrap_or_else(|_| "frontend/dist".into()),
            ai_base_url: env::var("AI_BASE_URL")
                .unwrap_or_else(|_| "https://api.openai.com/v1".into()),
            ai_model: env::var("AI_MODEL").unwrap_or_else(|_| "gpt-4o-mini".into()),
            ai_api_key: env::var("AI_API_KEY")
                .ok()
                .or_else(|| env::var("OPENAI_API_KEY").ok()),
            max_rows: env::var("MAX_ROWS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(1000),
            max_agent_steps: env::var("MAX_AGENT_STEPS")
                .ok()
                .and_then(|v| v.parse().ok())
                .filter(|steps: &usize| *steps > 0 && *steps <= 24)
                .unwrap_or(8),
            app_key: env::var("APP_KEY").ok().filter(|s| !s.trim().is_empty()),
            sso_api_key: env::var("SSO_API_KEY")
                .ok()
                .filter(|s| !s.trim().is_empty()),
            mail_mailer: env::var("MAIL_MAILER").unwrap_or_else(|_| "log".into()),
            mail_scheme: env::var("MAIL_SCHEME").unwrap_or_default(),
            mail_host: env::var("MAIL_HOST").unwrap_or_default(),
            mail_port: env::var("MAIL_PORT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(587),
            mail_username: env::var("MAIL_USERNAME").unwrap_or_default(),
            mail_password: env::var("MAIL_PASSWORD").unwrap_or_default(),
            mail_encryption: env::var("MAIL_ENCRYPTION").unwrap_or_default(),
            mail_from_address: env::var("MAIL_FROM_ADDRESS").unwrap_or_default(),
            mail_from_name: env::var("MAIL_FROM_NAME").unwrap_or_else(|_| "darkotech AI".into()),
            erp_guidance_url: env::var("ERP_GUIDANCE_URL")
                .ok()
                .filter(|s| !s.trim().is_empty()),
        })
    }
}

/// Menyusun URL koneksi dari variabel `DB_*` agar `.env` Laravel bisa dipakai apa adanya.
fn build_database_url() -> anyhow::Result<String> {
    let host = env::var("DB_HOST").map_err(|_| {
        anyhow::anyhow!("DATABASE_URL belum diset dan DB_HOST juga tidak ada. Lihat .env.example.")
    })?;
    let port = env::var("DB_PORT").unwrap_or_else(|_| "5432".into());
    let database =
        env::var("DB_DATABASE").map_err(|_| anyhow::anyhow!("DB_DATABASE belum diset."))?;
    let username = env::var("DB_USERNAME").unwrap_or_default();
    let password = env::var("DB_PASSWORD").unwrap_or_default();

    Ok(format!(
        "postgres://{}:{}@{}:{}/{}",
        encode(&username),
        encode(&password),
        host,
        port,
        database
    ))
}

/// Percent-encode karakter yang tidak aman di bagian userinfo URL.
fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}
