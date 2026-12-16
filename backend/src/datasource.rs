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

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct ConnectionRow {
    pub id: i64,
    pub name: String,
    pub code: Option<String>,
    pub driver: String,
    pub host: Option<String>,
    pub port: Option<i32>,
    pub database: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub schema: Option<String>,
    pub added_by: Option<i64>,
    pub ssl_mode: Option<String>,
    pub connection_timeout: Option<i32>,
    pub use_ssh: Option<bool>,
    pub ssh_host: Option<String>,
    pub ssh_port: Option<i32>,
    pub ssh_username: Option<String>,
    pub ssh_auth_type: Option<String>,
    pub ssh_password: Option<String>,
    pub ssh_private_key: Option<String>,
    pub table_filters: Option<String>,
    pub description: Option<String>,
}

/// Kolom standar yang dibaca dari `database_connections`.
pub(crate) const CONNECTION_COLUMNS: &str = "id, name, code, driver, COALESCE(host, '') AS host, port,
    \"database\", username, password, schema, added_by, ssl_mode,
    COALESCE(connection_timeout, 30) AS connection_timeout,
    COALESCE(use_ssh, false) AS use_ssh, ssh_host, COALESCE(ssh_port, 22) AS ssh_port,
    ssh_username, COALESCE(ssh_auth_type, 'password') AS ssh_auth_type,
    ssh_password, ssh_private_key, table_filters, description";

/// Sumber data yang siap dipakai.
#[derive(Clone)]
pub struct Source {
    /// Id baris `database_connections`, dipakai untuk memuat aturan penyaring baris.
    pub id: i64,
    /// Pemilik sumber data; admin yang menambahkannya bebas dari penyaringan baris.
    pub added_by: Option<i64>,
    /// Nama yang aman ditampilkan ke pengguna, mis. "Gudang Penjualan".
    pub label: String,
    /// Kode sumber data, yaitu kolom `database` pada aplikasi lama.
    pub code: String,
    /// Driver yang dipakai, dipakai untuk menyusun kueri khusus driver.
    pub driver: Option<Driver>,
    pub backend: Backend,
    /// Regex nama tabel yang disembunyikan, dipisah baris baru.
    pub table_filters: Option<String>,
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
    let columns = format!("SELECT {CONNECTION_COLUMNS} FROM database_connections WHERE is_active = true");
    let columns = columns.as_str();

    let row: Option<ConnectionRow> = match code {
        Some(code) => {
            sqlx::query_as(&format!(
                "{columns} AND (\"database\" = $1 OR code = $1)
                 ORDER BY is_default DESC, id
                 LIMIT 1"
            ))
            .bind(code)
            .fetch_optional(&state.db)
            .await?
        }
        None => {
            sqlx::query_as(&format!(
                "{columns}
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
            id: 0,
            added_by: None,
            label: "database aplikasi".into(),
            code: String::new(),
            driver: Some(Driver::Postgres),
            backend: Backend::Postgres(pool),
            table_filters: None,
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

    let source = build_source(state, &row, &password).await?;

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
    let patterns: Vec<regex::Regex> = source
        .table_filters
        .as_deref()
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter_map(|line| regex::Regex::new(&format!("(?i){line}")).ok())
        .collect();
    Ok(rows
        .into_iter()
        .filter(|(_, table, _)| !patterns.iter().any(|pattern| pattern.is_match(table)))
        .map(|(schema, table, _)| format!("{schema}.{table}"))
        .collect())
}

/// Membangun sumber data langsung dari id koneksi.
///
/// Dipakai saat beberapa koneksi berbagi nama database yang sama (mis. MySQL
/// dan SQL Server sama-sama memakai `penjualan`), sehingga pencarian lewat kode
/// bisa menunjuk koneksi yang salah.
pub async fn source_by_id(state: &AppState, id: i64) -> Result<Source, AppError> {
    let row: Option<ConnectionRow> = sqlx::query_as(&format!(
        "SELECT {CONNECTION_COLUMNS} FROM database_connections WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&state.db)
    .await?;

    let row = row.ok_or_else(|| AppError::BadRequest("Sumber data tidak ditemukan.".into()))?;
    let password = decrypt_secret(state, row.password.as_deref());
    build_source(state, &row, &password).await
}

/// Mengosongkan cache koneksi sumber data (padanan `clearTableCache`).
pub async fn clear_cache(state: &AppState) {
    state.sources.entries.lock().await.clear();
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
pub(crate) async fn build_source(
    state: &AppState,
    row: &ConnectionRow,
    password: &str,
) -> Result<Source, AppError> {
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

    // Bila memakai terowongan SSH, koneksi diarahkan ke port lokal terowongan.
    let mut target = row.clone();
    if row.use_ssh.unwrap_or(false) {
        let local_port = start_ssh_tunnel(state, row).await?;
        target.host = Some("127.0.0.1".to_string());
        target.port = Some(local_port as i32);
    }
    let row = &target;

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
        id: row.id,
        added_by: row.added_by,
        label,
        code,
        driver: Some(driver),
        backend,
        table_filters: row.table_filters.clone(),
    })
}

fn port_open(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(200),
    )
    .is_ok()
}

/// Menyalakan terowongan SSH memakai perintah `ssh` sistem, seperti aplikasi lama.
async fn start_ssh_tunnel(state: &AppState, row: &ConnectionRow) -> Result<u16, AppError> {
    let local_port: u16 = if row.id > 0 {
        (50000 + row.id) as u16
    } else {
        50000
    };
    if port_open(local_port) {
        return Ok(local_port);
    }

    let target_host = row.host.clone().unwrap_or_default();
    let target_port = row.port.unwrap_or(0);
    let ssh_host = row
        .ssh_host
        .clone()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| AppError::BadRequest("Host SSH wajib diisi.".into()))?;
    let ssh_port = row.ssh_port.unwrap_or(22);
    let ssh_user = row.ssh_username.clone().unwrap_or_default();
    let auth_type = row.ssh_auth_type.as_deref().unwrap_or("password");

    let forward = format!("{local_port}:{target_host}:{target_port}");
    let mut command; // tokio::process::Command
    let mut key_file: Option<std::path::PathBuf> = None;

    if auth_type == "key" {
        let key = decrypt_secret(state, row.ssh_private_key.as_deref());
        if key.trim().is_empty() {
            return Err(AppError::BadRequest(
                "Kunci privat SSH wajib diisi untuk autentikasi kunci.".into(),
            ));
        }
        let path = std::env::temp_dir().join(format!("darkoai_ssh_{}.key", row.id));
        std::fs::write(&path, key).map_err(|err| AppError::internal(format!("gagal menulis kunci SSH: {err}")))?;
        key_file = Some(path.clone());
        let key_arg = path.to_string_lossy().to_string();
        command = tokio::process::Command::new("ssh");
        command.args([
            "-N",
            "-L",
            &forward,
            "-i",
            &key_arg,
            "-p",
            &ssh_port.to_string(),
            "-o",
            "StrictHostKeyChecking=no",
            "-o",
            "UserKnownHostsFile=/dev/null",
            "-o",
            "ExitOnForwardFailure=yes",
            &format!("{ssh_user}@{ssh_host}"),
        ]);
    } else if cfg!(windows) {
        return Err(AppError::BadRequest(
            "Autentikasi kata sandi SSH tidak didukung di Windows. Gunakan kunci SSH.".into(),
        ));
    } else {
        let password = decrypt_secret(state, row.ssh_password.as_deref());
        command = tokio::process::Command::new("sshpass");
        command.args([
            "-p",
            &password,
            "ssh",
            "-N",
            "-L",
            &forward,
            "-p",
            &ssh_port.to_string(),
            "-o",
            "StrictHostKeyChecking=no",
            "-o",
            "UserKnownHostsFile=/dev/null",
            "-o",
            "ExitOnForwardFailure=yes",
            &format!("{ssh_user}@{ssh_host}"),
        ]);
    }

    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut child = command
        .spawn()
        .map_err(|err| AppError::BadRequest(format!("Program ssh tidak bisa dijalankan: {err}")))?;
    let pid = child.id();

    if row.id > 0 {
        if let Some(pid) = pid {
            let _ = sqlx::query("UPDATE database_connections SET ssh_pid = $2 WHERE id = $1")
                .bind(row.id)
                .bind(pid as i32)
                .execute(&state.db)
                .await;
        }
    }

    for _ in 0..30 {
        if port_open(local_port) {
            if let Some(path) = key_file {
                let _ = std::fs::remove_file(path);
            }
            return Ok(local_port);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let _ = child.kill().await;
    if let Some(path) = key_file {
        let _ = std::fs::remove_file(path);
    }
    Err(AppError::BadRequest(format!(
        "Gagal membuka terowongan SSH di port lokal {local_port}. Periksa kredensial SSH."
    )))
}

/// Menghentikan proses terowongan SSH milik sebuah koneksi.
pub async fn stop_ssh_tunnel(state: &AppState, id: i64) {
    let row: Option<(Option<i32>,)> =
        sqlx::query_as("SELECT ssh_pid FROM database_connections WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    if let Some((Some(pid),)) = row {
        if pid > 0 {
            let _ = tokio::process::Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/F"])
                .output()
                .await;
            let _ = tokio::process::Command::new("kill")
                .args(["-9", &pid.to_string()])
                .output()
                .await;
        }
        let _ = sqlx::query("UPDATE database_connections SET ssh_pid = NULL WHERE id = $1")
            .bind(id)
            .execute(&state.db)
            .await;
    }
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
    if let Some(mode) = row.ssl_mode.as_deref().map(str::trim) {
        options = match mode {
            "disable" => options.ssl_mode(sqlx::postgres::PgSslMode::Disable),
            "allow" => options.ssl_mode(sqlx::postgres::PgSslMode::Allow),
            "prefer" => options.ssl_mode(sqlx::postgres::PgSslMode::Prefer),
            "require" => options.ssl_mode(sqlx::postgres::PgSslMode::Require),
            "verify-ca" => options.ssl_mode(sqlx::postgres::PgSslMode::VerifyCa),
            "verify-full" => options.ssl_mode(sqlx::postgres::PgSslMode::VerifyFull),
            _ => options,
        };
    }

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
