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

use crate::driver::{self, Backend, ClickHouseClient, Driver, SqlServerClient};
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
    /// Kode sumber data, yaitu kolom `database` pada aplikasi lama.
    pub code: String,
    /// Driver yang dipakai, dipakai untuk menyusun kueri khusus driver.
    pub driver: Option<Driver>,
    pub backend: Backend,
}

/// Sumber data yang sudah dibuat, disimpan per koneksi beserta sidik jari pengaturannya.
struct Cached {
    fingerprint: String,
    source: Source,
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

/// Daftar sumber data aktif beserta kodenya.
///
/// Kode yang dipakai adalah kolom `database`, sama seperti `execute_query` pada
/// aplikasi lama. Bila kolom itu kosong, dipakai kolom `code` agar data lama tetap jalan.
pub async fn active_sources(state: &AppState) -> Result<Vec<SourceInfo>, AppError> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT COALESCE(NULLIF(\"database\", ''), code, ''), name
         FROM database_connections
         WHERE is_active = true
         ORDER BY is_default DESC, id",
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|(code, name)| SourceInfo {
            label: label_of(&name, Some(&code)),
            code,
            tables: Vec::new(),
        })
        .collect())
}

/// Keterangan sumber data yang dipakai untuk menyusun daftar pada prompt.
#[derive(Clone, Debug)]
pub struct SourceInfo {
    pub label: String,
    pub code: String,
    /// Nama tabel `schema.tabel` agar model tidak menebak nama tabel.
    pub tables: Vec<String>,
}

/// Mengambil koneksi berdasarkan kode database seperti `execute_query` di Laravel.
///
/// Bila kode kosong, dipakai koneksi pertama yang aktif. Kode yang tidak dikenal
/// ditolak agar model tidak diam-diam membaca database yang salah.
pub async fn source_for(state: &AppState, code: Option<&str>) -> Result<Source, AppError> {
    let code = code.map(str::trim).filter(|c| !c.is_empty());

    // Aplikasi lama memakai kolom `database` sebagai kode; kolom `code` diterima
    // sebagai padanan agar data yang sudah ada tidak perlu diubah.
    const COLUMNS: &str = "SELECT id, name, code, driver, COALESCE(host, '') AS host, port,
                                  \"database\", username, password, schema
                           FROM database_connections
                           WHERE is_active = true";

    let row: Option<ConnectionRow> = match code {
        Some(code) => {
            sqlx::query_as(&format!(
                "{COLUMNS} AND (\"database\" = $1 OR code = $1)
                 ORDER BY is_default DESC, id
                 LIMIT 1"
            ))
            .bind(code)
            .fetch_optional(&state.db)
            .await?
        }
        None => {
            sqlx::query_as(&format!(
                "{COLUMNS}
                 ORDER BY is_default DESC, id
                 LIMIT 1"
            ))
            .fetch_optional(&state.db)
            .await?
        }
    };

    let Some(row) = row else {
        if let Some(code) = code {
            return Err(AppError::BadRequest(format!(
                "Sumber data \"{code}\" tidak tersedia atau sedang tidak aktif."
            )));
        }
        // Belum ada sumber data: pakai database aplikasi agar sistem tetap berjalan.
        // Pool-nya terpisah supaya analisis yang panjang tidak menghabiskan koneksi
        // yang dipakai permintaan halaman lain.
        tracing::warn!(
            "database_connections tidak berisi koneksi aktif; analisis memakai DATABASE_URL"
        );
        let pool = fallback_pool(state).await?;
        return Ok(Source {
            label: "database aplikasi".into(),
            code: String::new(),
            driver: Some(Driver::Postgres),
            backend: Backend::Postgres(pool),
        });
    };

    let password = decrypt_secret(state, row.password.as_deref());

    // Driver yang tidak dikenal ditolak lebih awal agar tidak membaca sumber yang salah.
    Driver::parse(&row.driver).ok_or_else(|| {
        AppError::BadRequest(format!(
            "Sumber data \"{}\" memakai driver \"{}\" yang belum didukung. \
             Pilihan yang tersedia: PostgreSQL, MySQL, SQL Server, SQLite, ClickHouse.",
            row.name, row.driver
        ))
    })?;

    let cache = state.sources.entries.lock().await;
    let print = fingerprint(&row, &password);
    if let Some(hit) = cache.get(&row.id) {
        if hit.fingerprint == print {
            return Ok(hit.source.clone());
        }
    }
    drop(cache);

    let source = build_source(&row, &password).await?;

    state.sources.entries.lock().await.insert(
        row.id,
        Arc::new(Cached {
            fingerprint: print,
            source: source.clone(),
        }),
    );

    Ok(source)
}

/// Nama tabel yang bisa dibaca pada sebuah sumber data, dalam bentuk `schema.tabel`.
pub async fn table_names(source: &Source) -> Result<Vec<String>, AppError> {
    let rows = driver::tables(&source.backend).await?;
    Ok(rows
        .into_iter()
        .map(|(schema, table, _)| format!("{schema}.{table}"))
        .collect())
}

/// Membangun sumber data langsung dari id koneksi.
///
/// Dipakai saat beberapa koneksi berbagi nama database yang sama (mis. MySQL
/// dan SQL Server sama-sama memakai `penjualan`), sehingga pencarian lewat kode
/// bisa menunjuk koneksi yang salah.
pub async fn source_by_id(state: &AppState, id: i64) -> Result<Source, AppError> {
    let row: Option<ConnectionRow> = sqlx::query_as(
        "SELECT id, name, code, driver, COALESCE(host, '') AS host, port,
                \"database\", username, password, schema
         FROM database_connections
         WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;

    let row = row.ok_or_else(|| AppError::BadRequest("Sumber data tidak ditemukan.".into()))?;
    let password = decrypt_secret(state, row.password.as_deref());
    build_source(&row, &password).await
}

/// Menguji sebuah sumber data dan melaporkan versi server serta jumlah tabel.
///
/// Dipakai tombol "Uji koneksi" pada halaman admin. Jalurnya sama persis dengan
/// yang dipakai saat menjawab pertanyaan, jadi hasil uji yang berhasil berarti
/// analisis juga akan berjalan.
pub async fn probe(state: &AppState, id: i64) -> Result<(String, usize), AppError> {
    // Koneksi dibaca langsung dari tabel agar uji ini juga bekerja untuk sumber
    // data yang sedang tidak aktif.
    let source = source_by_id(state, id).await?;

    let driver = source.driver.unwrap_or(Driver::Postgres);
    let version = driver::server_version(&source.backend, driver).await?;
    let count = driver::tables(&source.backend).await?.len();
    tracing::info!(code = %source.code, %driver, tables = count, "uji koneksi berhasil");

    Ok((version, count))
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

/// Membangun koneksi untuk sebuah sumber data sesuai drivernya.
///
/// Setiap driver punya cara menghubung sendiri: PostgreSQL, MySQL, dan SQLite
/// memakai pool SQLx; SQL Server memakai satu koneksi TDS berurutan; ClickHouse
/// memakai HTTP seperti driver `bavix/laravel-clickhouse` pada aplikasi lama.
async fn build_source(row: &ConnectionRow, password: &str) -> Result<Source, AppError> {
    let driver = Driver::parse(&row.driver).ok_or_else(|| {
        AppError::BadRequest(format!(
            "Sumber data \"{}\" memakai driver \"{}\" yang belum didukung. \
             Pilihan yang tersedia: PostgreSQL, MySQL, SQL Server, SQLite, ClickHouse.",
            row.name, row.driver
        ))
    })?;

    let label = label_of(&row.name, row.code.as_deref());
    let code = row
        .database
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .or(row.code.as_deref())
        .unwrap_or_default()
        .to_string();

    let backend = match driver {
        Driver::Postgres => Backend::Postgres(build_postgres_pool(row, password).await?),
        Driver::MySql => Backend::MySql(build_mysql_pool(row, password).await?),
        Driver::Sqlite => Backend::Sqlite(build_sqlite_pool(row).await?),
        Driver::ClickHouse => Backend::ClickHouse(build_clickhouse(row, password)?),
        Driver::SqlServer => {
            let host = require_host(row)?;
            let database = require_database(row)?;
            let user = row.username.as_deref().unwrap_or("").trim();
            let config = crate::sqlserver::build_config(
                host,
                resolve_port(row, driver),
                database,
                user,
                password,
            );
            Backend::SqlServer(Arc::new(Mutex::new(SqlServerClient::new(config))))
        }
    };

    Ok(Source {
        label,
        code,
        driver: Some(driver),
        backend,
    })
}

/// Alamat server wajib diisi untuk semua driver kecuali SQLite.
fn require_host(row: &ConnectionRow) -> Result<&str, AppError> {
    row.host
        .as_deref()
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .ok_or_else(|| {
            AppError::BadRequest(format!(
                "Sumber data \"{}\" belum mengisi alamat server.",
                row.name
            ))
        })
}

/// Nama database wajib diisi kecuali untuk SQLite, yang memakai jalur berkas.
fn require_database(row: &ConnectionRow) -> Result<&str, AppError> {
    row.database
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .ok_or_else(|| {
            AppError::BadRequest(format!(
                "Sumber data \"{}\" belum mengisi nama database.",
                row.name
            ))
        })
}

/// Port yang dipakai: isian admin, atau port bawaan driver.
fn resolve_port(row: &ConnectionRow, driver: Driver) -> u16 {
    row.port
        .and_then(|p| u16::try_from(p).ok())
        .or_else(|| driver.default_port())
        .unwrap_or(5432)
}

async fn build_postgres_pool(row: &ConnectionRow, password: &str) -> Result<PgPool, AppError> {
    let host = require_host(row)?;
    let database = require_database(row)?;
    let port = resolve_port(row, Driver::Postgres);

    let mut options = sqlx::postgres::PgConnectOptions::new()
        .host(host)
        .port(port)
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

    pool_options.connect_with(options).await.map_err(|err| {
        tracing::error!(error = %err, host = %host, database = %database, "koneksi sumber data gagal");
        AppError::BadRequest(format!(
            "Sumber data \"{}\" tidak bisa dihubungi. Periksa pengaturan koneksinya.",
            row.name
        ))
    })
}

async fn build_mysql_pool(
    row: &ConnectionRow,
    password: &str,
) -> Result<sqlx::MySqlPool, AppError> {
    let host = require_host(row)?;
    let database = require_database(row)?;
    let port = resolve_port(row, Driver::MySql);

    let mut options = sqlx::mysql::MySqlConnectOptions::new()
        .host(host)
        .port(port)
        .database(database);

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

    sqlx::mysql::MySqlPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(10))
        .connect_with(options)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, host = %host, database = %database, "koneksi MySQL gagal");
            AppError::BadRequest(format!(
                "Sumber data \"{}\" tidak bisa dihubungi. Periksa pengaturan koneksinya.",
                row.name
            ))
        })
}

/// SQLite memakai kolom `database` sebagai jalur berkas, seperti aplikasi lama.
async fn build_sqlite_pool(row: &ConnectionRow) -> Result<sqlx::SqlitePool, AppError> {
    let path = row
        .database
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .or_else(|| row.host.as_deref().map(str::trim).filter(|h| !h.is_empty()))
        .unwrap_or(":memory:");

    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false)
        .read_only(true);

    sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(10))
        .connect_with(options)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, path = %path, "koneksi SQLite gagal");
            AppError::BadRequest(format!(
                "Sumber data \"{}\" tidak bisa dibuka. Periksa lokasi berkas datanya.",
                row.name
            ))
        })
}

/// ClickHouse memakai protokol HTTP, sama seperti driver bavix di aplikasi lama.
fn build_clickhouse(row: &ConnectionRow, password: &str) -> Result<ClickHouseClient, AppError> {
    let host = require_host(row)?;
    let port = resolve_port(row, Driver::ClickHouse);

    // Port 8443 berarti HTTPS, sama seperti `https` pada adapter aplikasi lama.
    let scheme = if port == 8443 { "https" } else { "http" };

    Ok(ClickHouseClient {
        base_url: format!("{scheme}://{host}:{port}/"),
        user: row
            .username
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .unwrap_or("default")
            .to_string(),
        password: password.to_string(),
        database: row
            .database
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .unwrap_or("default")
            .to_string(),
    })
}
