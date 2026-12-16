use std::str::FromStr;
use std::sync::Arc;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;

use crate::config::Config;
use crate::datasource::SourceCache;

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<Config>,
    pub http: reqwest::Client,
    /// Pool sumber data bisnis, dibuat sekali per koneksi lalu dipakai ulang.
    pub sources: Arc<SourceCache>,
    /// Pool analisis untuk `DATABASE_URL` saat belum ada sumber data terdaftar.
    pub fallback: Arc<tokio::sync::Mutex<Option<PgPool>>>,
    /// Token SSO sekali pakai: token -> (user_id, waktu kedaluwarsa).
    pub sso_tokens: Arc<tokio::sync::Mutex<std::collections::HashMap<String, (i64, std::time::Instant)>>>,
    /// Pembatas laju sederhana: kunci -> (jumlah, awal jendela).
    pub rate_limits: Arc<tokio::sync::Mutex<std::collections::HashMap<String, (u32, std::time::Instant)>>>,
}

impl AppState {
    pub async fn new(config: Config) -> anyhow::Result<Self> {
        let connect_options =
            PgConnectOptions::from_str(&config.database_url)?.application_name("darkoai-api");

        // Nama skema sudah divalidasi di Config (hanya alfanumerik dan underscore),
        // jadi aman disisipkan sebagai identifier berkutip.
        let set_search_path = config
            .database_schema
            .as_ref()
            .map(|schema| format!("SET search_path TO \"{schema}\", public"));

        let mut pool_options = PgPoolOptions::new()
            .max_connections(10)
            .acquire_timeout(std::time::Duration::from_secs(10));

        if let Some(stmt) = set_search_path {
            // Dijalankan untuk setiap koneksi baru: SET pada satu koneksi pool tidak
            // berlaku untuk koneksi lain yang dibuat kemudian.
            pool_options = pool_options.after_connect(move |conn, _meta| {
                let stmt = stmt.clone();
                Box::pin(async move {
                    sqlx::query(&stmt).execute(&mut *conn).await?;
                    Ok(())
                })
            });
        }

        let pool = pool_options.connect_with(connect_options).await?;

        let http = reqwest::Client::builder()
            .user_agent("DarkoAI/0.1")
            .timeout(std::time::Duration::from_secs(120))
            .build()?;

        Ok(Self {
            db: pool,
            config: Arc::new(config),
            http,
            sources: Arc::new(SourceCache::new()),
            fallback: Arc::new(tokio::sync::Mutex::new(None)),
            sso_tokens: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            rate_limits: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
        })
    }

    pub async fn health(&self) -> Result<(), sqlx::Error> {
        sqlx::query("SELECT 1").execute(&self.db).await.map(|_| ())
    }
}
