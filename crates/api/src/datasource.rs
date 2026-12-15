//! Penentuan database bisnis yang dianalisis.
//!
//! Laravel tidak membaca data bisnis dari database aplikasi. Setiap analisis mengambil
//! baris `database_connections` yang aktif lalu membangun koneksi dari kolomnya, dengan
//! kata sandi didekripsi memakai `APP_KEY`.
//!
//! Modul ini meniru alur tersebut: koneksi aktif dipilih (yang bertanda bawaan didahulukan),
//! kredensialnya didekripsi, lalu pool-nya disimpan agar tidak dibuat ulang setiap pertanyaan.
//! Bila tidak ada koneksi aktif sama sekali, `DATABASE_URL` dipakai sebagai cadangan supaya
//! pemasangan baru tetap bisa dijalankan sebelum admin mengisi sumber data.

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tokio::sync::Mutex;

use crate::{crypt::LaravelKey, error::AppError, state::AppState};

#[derive(Debug, sqlx::FromRow)]
struct ConnectionRow {
    id: i64,
    name: String,
    code: Option<String>,
    driver: String,
    host: Option<String>,
    port: Option<i32>,
    database: Option<String>,
    username: Option<String>,
    password: Option<String>,
    schema: Option<String>,
}

/// Sumber data yang siap dipakai.
#[derive(Clone)]
pub struct Source {
    /// Nama yang aman ditampilkan ke pengguna, mis. "Gudang Penjualan".
    pub label: String,
    pub pool: PgPool,
    /// Apakah pool ini berasal dari tabel koneksi, atau cadangan `DATABASE_URL`.
    pub is_configured: bool,
}

/// Pool yang sudah dibuat, disimpan per koneksi beserta sidik jari pengaturannya.
struct Cached {
    fingerprint: String,
    pool: PgPool,
    label: String,
}

#[derive(Default)]
pub struct SourceCache {
    entries: Mutex<HashMap<i64, Arc<Cached>>>,
}

impl SourceCache {
    pub fn new() -> Self {
        Self::default()
    }
}

fn fingerprint(row: &ConnectionRow, password: &str) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}",
        row.driver,
        row.host.as_deref().unwrap_or(""),
        row.port.unwrap_or(0),
        row.database.as_deref().unwrap_or(""),
        row.username.as_deref().unwrap_or(""),
        password,
        row.schema.as_deref().unwrap_or(""),
        row.code.as_deref().unwrap_or("")
    )
}

/// Nama sumber data untuk ditampilkan pada jawaban.
pub fn label_of(row_name: &str, code: Option<&str>) -> String {
    match code.filter(|c| !c.trim().is_empty()) {
        Some(code) => format!("{row_name} ({code})"),
        None => row_name.to_string(),
    }
}

/// Mengambil koneksi aktif yang dipakai untuk analisis.
pub async fn active_source(state: &AppState) -> Result<Source, AppError> {
    let row: Option<ConnectionRow> = sqlx::query_as(
        "SELECT id, name, code, driver, COALESCE(host, '') AS host, port,
                \"database\", username, password, schema
         FROM database_connections
         WHERE is_active = true
         ORDER BY is_default DESC, id
         LIMIT 1",
    )
    .fetch_optional(&state.db)
    .await?;

    let Some(row) = row else {
        // Belum ada sumber data: pakai database aplikasi agar sistem tetap berjalan.
        // Pool-nya terpisah supaya analisis yang panjang tidak menghabiskan koneksi
        // yang dipakai permintaan halaman lain.
        tracing::warn!(
            "database_connections tidak berisi koneksi aktif; analisis memakai DATABASE_URL"
        );
        let pool = fallback_pool(state).await?;
        return Ok(Source {
            label: "database aplikasi".into(),
            pool,
            is_configured: false,
        });
    };

    let password = decrypt_secret(state, row.password.as_deref());

    if !is_postgres(&row.driver) {
        return Err(AppError::BadRequest(format!(
            "Sumber data \"{}\" memakai {} yang belum didukung. Saat ini hanya PostgreSQL.",
            row.name, row.driver
        )));
    }

    let cache = state.sources.entries.lock().await;
    let print = fingerprint(&row, &password);
    if let Some(hit) = cache.get(&row.id) {
        if hit.fingerprint == print {
            return Ok(Source {
                label: hit.label.clone(),
                pool: hit.pool.clone(),
                is_configured: true,
            });
        }
    }
    drop(cache);

    let pool = build_pool(&row, &password).await?;
    let label = label_of(&row.name, row.code.as_deref());

    state.sources.entries.lock().await.insert(
        row.id,
        Arc::new(Cached {
            fingerprint: print,
            pool: pool.clone(),
            label: label.clone(),
        }),
    );

    Ok(Source {
        label,
        pool,
        is_configured: true,
    })
}

/// Pool cadangan untuk `DATABASE_URL`, dipakai saat belum ada sumber data terdaftar.
async fn fallback_pool(state: &AppState) -> Result<PgPool, AppError> {
    let mut guard = state.fallback.lock().await;
    if let Some(pool) = guard.as_ref() {
        return Ok(pool.clone());
    }

    let options = sqlx::postgres::PgConnectOptions::from_str(&state.config.database_url)
        .map_err(|e| {
            AppError::BadRequest(format!("Pengaturan database aplikasi tidak valid: {e}"))
        })?
        .application_name("darkoai-api-analisis");

    // search_path mengikuti konfigurasi aplikasi agar perilakunya sama.
    let search_path = state
        .config
        .database_schema
        .as_ref()
        .map(|s| format!("SET search_path TO \"{s}\", public"));

    let mut pool_options = PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(10));

    if let Some(stmt) = search_path {
        pool_options = pool_options.after_connect(move |conn, _meta| {
            let stmt = stmt.clone();
            Box::pin(async move {
                sqlx::query(&stmt).execute(&mut *conn).await?;
                Ok(())
            })
        });
    }

    let pool = pool_options.connect_with(options).await.map_err(|err| {
        tracing::error!(error = %err, "pool cadangan gagal dibuat");
        AppError::BadRequest("Database aplikasi tidak bisa dihubungi.".into())
    })?;

    *guard = Some(pool.clone());
    Ok(pool)
}

fn is_postgres(driver: &str) -> bool {
    matches!(
        driver.trim().to_lowercase().as_str(),
        "pgsql" | "postgres" | "postgresql"
    )
}

/// Mendekripsi nilai kolom rahasia. Nilai yang belum terenkripsi dikembalikan apa adanya.
fn decrypt_secret(state: &AppState, value: Option<&str>) -> String {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return String::new();
    };

    let Some(raw_key) = state.config.app_key.as_deref() else {
        tracing::warn!("APP_KEY tidak diset; kata sandi koneksi dipakai apa adanya");
        return value.to_string();
    };

    match LaravelKey::parse(raw_key) {
        Ok(key) => key.decrypt_if_encrypted(value),
        Err(err) => {
            tracing::warn!(error = %err, "APP_KEY tidak bisa dibaca");
            value.to_string()
        }
    }
}

async fn build_pool(row: &ConnectionRow, password: &str) -> Result<PgPool, AppError> {
    let host = row
        .host
        .as_deref()
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .ok_or_else(|| {
            AppError::BadRequest(format!(
                "Sumber data \"{}\" belum mengisi alamat server.",
                row.name
            ))
        })?;

    let database = row
        .database
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .ok_or_else(|| {
            AppError::BadRequest(format!(
                "Sumber data \"{}\" belum mengisi nama database.",
                row.name
            ))
        })?;

    let mut options = sqlx::postgres::PgConnectOptions::new()
        .host(host)
        .port(u16::try_from(row.port.unwrap_or(5432)).unwrap_or(5432))
        .database(database)
        .application_name("darkoai-api");

    if let Some(user) = row
        .username
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        options = options.username(user);
    }
    if !password.is_empty() {
        options = options.password(password);
    }

    // search_path mengikuti kolom `schema`, sama seperti konfigurasi Laravel.
    let search_path = row
        .schema
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .map(|s| format!("SET search_path TO \"{s}\", public"));

    let mut pool_options = PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(10));

    if let Some(stmt) = search_path {
        pool_options = pool_options.after_connect(move |conn, _meta| {
            let stmt = stmt.clone();
            Box::pin(async move {
                sqlx::query(&stmt).execute(&mut *conn).await?;
                Ok(())
            })
        });
    }

    let pool = pool_options.connect_with(options).await.map_err(|err| {
        tracing::error!(error = %err, host = %host, database = %database, "koneksi sumber data gagal");
        AppError::BadRequest(format!(
            "Sumber data \"{}\" tidak bisa dihubungi. Periksa pengaturan koneksinya.",
            row.name
        ))
    })?;

    Ok(pool)
}
