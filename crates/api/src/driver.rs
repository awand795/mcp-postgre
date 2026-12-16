//! Lapisan driver basis data.
//!
//! Aplikasi lama melayani enam driver: PostgreSQL, MySQL/MariaDB, SQL Server,
//! SQLite, dan ClickHouse. Modul ini menyamakan semuanya di balik satu tipe
//! `Backend`, sehingga pemanggil tidak perlu tahu driver mana yang dipakai.
//!
//! Setiap operasi mengembalikan bentuk yang sama: daftar nama tabel, daftar
//! schema, keterangan kolom, dan hasil tabel. Jenis nilai hasil dikonversi ke
//! bentuk JSON yang seragam agar tampilan dapat menampilkan angka, tanggal, dan
//! teks tanpa membedakan driver.

use std::fmt;
use std::sync::Arc;

use serde_json::{json, Map, Value};
use sqlx::mysql::{MySqlPool, MySqlRow};
use sqlx::postgres::{PgPool, PgRow};
use sqlx::sqlite::{SqlitePool, SqliteRow};
use sqlx::{Column, Executor, Row, TypeInfo, ValueRef};
use tokio::sync::Mutex;

use crate::error::AppError;

/// Driver yang dikenali, sama dengan `DriverFactory` pada aplikasi lama.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    Postgres,
    MySql,
    SqlServer,
    Sqlite,
    ClickHouse,
}

impl Driver {
    /// Membaca nama driver dari kolom `driver`. `mariadb` memakai jalur MySQL,
    /// `mssql` adalah sebutan lain untuk SQL Server.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "pgsql" | "postgres" | "postgresql" => Some(Self::Postgres),
            "mysql" | "mariadb" => Some(Self::MySql),
            "sqlsrv" | "mssql" | "sqlserver" => Some(Self::SqlServer),
            "sqlite" | "sqlite3" => Some(Self::Sqlite),
            "clickhouse" => Some(Self::ClickHouse),
            _ => None,
        }
    }

    /// Port bawaan, dipakai bila kolom `port` kosong.
    pub fn default_port(self) -> Option<u16> {
        match self {
            Self::Postgres => Some(5432),
            Self::MySql => Some(3306),
            Self::SqlServer => Some(1433),
            Self::ClickHouse => Some(8123),
            Self::Sqlite => None,
        }
    }

    /// Schema bawaan, mengikuti `DriverAdapter::defaultSchema` pada aplikasi lama.
    pub fn default_schema(self) -> Option<&'static str> {
        match self {
            Self::Postgres => Some("public"),
            Self::SqlServer => Some("dbo"),
            Self::Sqlite => Some("main"),
            Self::MySql | Self::ClickHouse => None,
        }
    }

    /// Nama yang ditampilkan pada pesan bila driver tidak dikenal.
    pub fn label(self) -> &'static str {
        match self {
            Self::Postgres => "PostgreSQL",
            Self::MySql => "MySQL",
            Self::SqlServer => "SQL Server",
            Self::Sqlite => "SQLite",
            Self::ClickHouse => "ClickHouse",
        }
    }
}

impl fmt::Display for Driver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Satu koneksi siap pakai untuk sebuah sumber data.
#[derive(Clone)]
pub enum Backend {
    Postgres(PgPool),
    MySql(MySqlPool),
    Sqlite(SqlitePool),
    ClickHouse(ClickHouseClient),
    SqlServer(Arc<Mutex<SqlServerClient>>),
}

/// Pengaturan klien ClickHouse berbasis HTTP.
///
/// Aplikasi lama memakai driver HTTP (`bavix/laravel-clickhouse`), jadi jalur yang
/// sama dipakai di sini: satu permintaan HTTP per kueri, tanpa pool koneksi.
#[derive(Clone, Debug)]
pub struct ClickHouseClient {
    pub base_url: String,
    pub user: String,
    pub password: String,
    pub database: String,
}

/// Klien SQL Server. Protokolnya berurutan, jadi satu koneksi dipakai bergantian.
pub struct SqlServerClient {
    pub config: tiberius::Config,
}

/// Keterangan satu kolom hasil kueri.
#[derive(Clone, Debug)]
pub struct ColumnMeta {
    pub name: String,
    pub type_name: String,
}

/// Hasil kueri dalam bentuk seragam.
#[derive(Debug, Default)]
pub struct Tabular {
    pub columns: Vec<String>,
    pub types: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

impl Tabular {
    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Nama tabel, schema, dan pencarian
// ---------------------------------------------------------------------------

/// Daftar tabel dan view pada sebuah sumber data.
///
/// Nilai kembali berisi skema, nama tabel, dan jenis objek (`table` atau `view`).
pub async fn tables(backend: &Backend) -> Result<Vec<(String, String, String)>, AppError> {
    let rows: Vec<(String, String, String)> = match backend {
        Backend::Postgres(pool) => sqlx::query_as(
            "SELECT table_schema, table_name,
                    CASE WHEN table_type = 'VIEW' THEN 'view' ELSE 'table' END
             FROM information_schema.tables
             WHERE table_schema NOT IN ('pg_catalog','information_schema','pg_toast')
               AND table_type IN ('BASE TABLE','VIEW')
             ORDER BY table_schema, table_name",
        )
        .fetch_all(pool)
        .await?,
        Backend::MySql(pool) => sqlx::query_as(
            // MySQL 8 melaporkan sebagian kolom `information_schema` sebagai
            // biner, jadi semua kolom teks di-`CAST` lebih dulu agar terbaca
            // sebagai teks. Nama schema diambil dari koneksi yang sedang aktif.
            "SELECT CAST(TABLE_SCHEMA AS CHAR), CAST(TABLE_NAME AS CHAR),
                    CASE WHEN TABLE_TYPE = 'VIEW' THEN 'view' ELSE 'table' END
             FROM information_schema.TABLES
             WHERE TABLE_TYPE IN ('BASE TABLE','VIEW')
               AND TABLE_SCHEMA NOT IN ('mysql','information_schema','performance_schema','sys')
               AND TABLE_SCHEMA = DATABASE()
             ORDER BY TABLE_SCHEMA, TABLE_NAME",
        )
        .fetch_all(pool)
        .await?,
        Backend::Sqlite(pool) => {
            let rows: Vec<(String, String, String)> = sqlx::query_as(
                "SELECT 'main', name, type
                 FROM sqlite_master
                 WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%'
                 ORDER BY type DESC, name",
            )
            .fetch_all(pool)
            .await?;
            rows
        }
        Backend::ClickHouse(client) => {
            let result = client
                .query(
                    "SELECT database, name,
                            multiIf(engine = 'View', 'view', 'table')
                     FROM system.tables
                     WHERE database NOT IN ('system','INFORMATION_SCHEMA','information_schema')
                     ORDER BY database, name",
                )
                .await?;
            result
                .rows
                .iter()
                .map(|row| (cell_text(row, 0), cell_text(row, 1), cell_text(row, 2)))
                .collect()
        }
        Backend::SqlServer(client) => {
            let mut lock = client.lock().await;
            let result = lock
                .query(
                    "SELECT s.name AS table_schema, t.name AS table_name, 'table' AS table_type
                     FROM sys.tables t
                     INNER JOIN sys.schemas s ON t.schema_id = s.schema_id
                     UNION ALL
                     SELECT s.name AS table_schema, v.name AS table_name, 'view' AS table_type
                     FROM sys.views v
                     INNER JOIN sys.schemas s ON v.schema_id = s.schema_id
                     ORDER BY table_schema, table_name",
                )
                .await?;
            result
                .rows
                .iter()
                .map(|row| {
                    (
                        cell_text(row, 0),
                        cell_text(row, 1),
                        cell_text(row, 2),
                    )
                })
                .collect()
        }
    };

    Ok(rows
        .into_iter()
        .filter(|(schema, table, _)| !is_system_schema(schema) && !table.is_empty())
        .collect())
}

/// Daftar schema yang terlihat oleh pengguna.
pub async fn schemas(backend: &Backend) -> Result<Vec<String>, AppError> {
    let mut names: Vec<String> = match backend {
        Backend::Postgres(pool) => {
            let rows: Vec<(String,)> = sqlx::query_as(
                "SELECT schema_name FROM information_schema.schemata
                 WHERE schema_name NOT IN ('pg_catalog','information_schema','pg_toast')
                 ORDER BY schema_name",
            )
            .fetch_all(pool)
            .await?;
            rows.into_iter().map(|(name,)| name).collect()
        }
        Backend::MySql(pool) => {
            let rows: Vec<(String,)> = sqlx::query_as(
                "SELECT CAST(SCHEMA_NAME AS CHAR) FROM information_schema.SCHEMATA
                 WHERE SCHEMA_NAME NOT IN ('mysql','information_schema','performance_schema','sys')
                 ORDER BY SCHEMA_NAME",
            )
            .fetch_all(pool)
            .await?;
            rows.into_iter().map(|(name,)| name).collect()
        }
        Backend::Sqlite(_) => vec!["main".to_string()],
        Backend::ClickHouse(client) => {
            let result = client
                .query("SELECT name FROM system.databases ORDER BY name")
                .await?;
            result
                .rows
                .iter()
                .map(|row| cell_text(row, 0))
                .filter(|name| !is_system_schema(name))
                .collect()
        }
        Backend::SqlServer(client) => {
            let mut lock = client.lock().await;
            let result = lock
                .query(
                    "SELECT name FROM sys.schemas
                     WHERE name NOT IN ('sys','INFORMATION_SCHEMA')
                     ORDER BY name",
                )
                .await?;
            result
                .rows
                .iter()
                .map(|row| cell_text(row, 0))
                .collect()
        }
    };

    names.sort();
    names.dedup();
    Ok(names)
}

/// Mencari tabel atau kolom berdasarkan kata kunci, seperti `search_schema`.
pub async fn search_tables(
    backend: &Backend,
    keyword: &str,
) -> Result<Vec<(String, String, Option<String>)>, AppError> {
    let keyword = keyword.trim();
    if keyword.is_empty() {
        return Err(AppError::BadRequest("Kata kunci wajib diisi.".into()));
    }
    let pattern = format!("%{}%", keyword.to_lowercase());

    let rows: Vec<(String, String, Option<String>)> = match backend {
        Backend::Postgres(pool) => sqlx::query_as(
            "SELECT c.table_schema, c.table_name,
                    obj_description((quote_ident(c.table_schema)||'.'||quote_ident(c.table_name))::regclass, 'pg_class')
             FROM information_schema.columns c
             WHERE c.table_schema NOT IN ('pg_catalog','information_schema')
               AND (lower(c.table_name) LIKE $1 OR lower(c.column_name) LIKE $1)
             GROUP BY c.table_schema, c.table_name
             ORDER BY c.table_schema, c.table_name
             LIMIT 40",
        )
        .bind(&pattern)
        .fetch_all(pool)
        .await?,
        Backend::MySql(pool) => sqlx::query_as(
            "SELECT CAST(TABLE_SCHEMA AS CHAR), CAST(TABLE_NAME AS CHAR),
                    CAST(TABLE_COMMENT AS CHAR)
             FROM information_schema.TABLES
             WHERE TABLE_SCHEMA = DATABASE()
               AND (LOWER(TABLE_NAME) LIKE ? OR TABLE_COMMENT LIKE ?)
             ORDER BY TABLE_NAME
             LIMIT 40",
        )
        .bind(&pattern)
        .bind(&pattern)
        .fetch_all(pool)
        .await?,
        Backend::Sqlite(pool) => sqlx::query_as(
            "SELECT 'main', name, NULL
             FROM sqlite_master
             WHERE type IN ('table','view') AND lower(name) LIKE ?
             ORDER BY name
             LIMIT 40",
        )
        .bind(&pattern)
        .fetch_all(pool)
        .await?,
        Backend::ClickHouse(client) => {
            let escaped = escape_literal(&pattern);
            let result = client
                .query(&format!(
                    "SELECT DISTINCT database, table
                     FROM system.columns
                     WHERE (lower(table) LIKE {escaped} OR lower(name) LIKE {escaped})
                       AND database NOT IN ('system','INFORMATION_SCHEMA','information_schema')
                     ORDER BY database, table
                     LIMIT 40"
                ))
                .await?;
            result
                .rows
                .iter()
                .map(|row| (cell_text(row, 0), cell_text(row, 1), None))
                .collect()
        }
        Backend::SqlServer(client) => {
            let mut lock = client.lock().await;
            let result = lock
                .query(&format!(
                    "SELECT TOP 40 s.name AS table_schema, t.name AS table_name,
                            CAST(ep.value AS NVARCHAR(MAX)) AS description
                     FROM sys.tables t
                     INNER JOIN sys.schemas s ON t.schema_id = s.schema_id
                     LEFT JOIN sys.extended_properties ep
                            ON ep.major_id = t.object_id AND ep.minor_id = 0
                           AND ep.name = 'MS_Description'
                     WHERE LOWER(t.name) LIKE {0} OR LOWER(s.name) LIKE {0}
                     ORDER BY s.name, t.name",
                    escape_literal(&pattern)
                ))
                .await?;
            result
                .rows
                .iter()
                .map(|row| {
                    let description = cell_opt_text(row, 2);
                    (cell_text(row, 0), cell_text(row, 1), description)
                })
                .collect()
        }
    };

    Ok(rows)
}

// ---------------------------------------------------------------------------
// Keterangan kolom
// ---------------------------------------------------------------------------

/// Keterangan kolom sebuah tabel: nama, tipe, boleh kosong, dan nilai bawaan.
pub async fn describe_table(
    backend: &Backend,
    schema: Option<&str>,
    table: &str,
) -> Result<(String, Vec<(String, String, bool, Option<String>)>), AppError> {
    let table = table.trim();
    if table.is_empty() {
        return Err(AppError::BadRequest("Nama tabel wajib diisi.".into()));
    }

    match backend {
        Backend::Postgres(pool) => {
            let found_schema = resolve_postgres_schema(pool, schema, table).await?;
            let rows: Vec<(String, String, bool, Option<String>)> = sqlx::query_as(
                "SELECT c.column_name,
                        c.data_type,
                        c.is_nullable = 'YES',
                        c.column_default
                 FROM information_schema.columns c
                 WHERE c.table_schema = $1 AND c.table_name = $2
                 ORDER BY c.ordinal_position",
            )
            .bind(&found_schema)
            .bind(table)
            .fetch_all(pool)
            .await?;
            Ok((found_schema, rows))
        }
        Backend::MySql(pool) => {
            // MySQL memakai nama database sebagai schema, jadi dipakai
            // `information_schema` dengan penyaring schema aktif.
            let schema_name = match schema.map(str::trim).filter(|s| !s.is_empty()) {
                Some(schema) => schema.to_string(),
                None => current_mysql_schema(pool).await?,
            };
            let rows: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
                "SELECT CAST(COLUMN_NAME AS CHAR), CAST(DATA_TYPE AS CHAR),
                        CAST(IS_NULLABLE AS CHAR), CAST(COLUMN_DEFAULT AS CHAR)
                 FROM information_schema.COLUMNS
                 WHERE TABLE_NAME = ? AND TABLE_SCHEMA = ?
                 ORDER BY ORDINAL_POSITION",
            )
            .bind(table)
            .bind(&schema_name)
            .fetch_all(pool)
            .await?;
            Ok((
                schema_name,
                rows.into_iter()
                    .map(|(name, kind, nullable, default)| {
                        (name, kind, nullable.eq_ignore_ascii_case("YES"), default)
                    })
                    .collect(),
            ))
        }
        Backend::Sqlite(pool) => {
            let quoted = quote_sqlite(table);
            let rows: Vec<(i64, String, String, i64, Option<String>, i64)> =
                sqlx::query_as(&format!("PRAGMA table_info({quoted})"))
                    .fetch_all(pool)
                    .await?;

            if rows.is_empty() {
                return Err(AppError::BadRequest(format!(
                    "Tabel \"{table}\" tidak ditemukan."
                )));
            }

            Ok((
                "main".to_string(),
                rows.into_iter()
                    .map(|(_, name, kind, not_null, default, _)| {
                        let kind = if kind.trim().is_empty() {
                            "text".to_string()
                        } else {
                            kind
                        };
                        (name, kind, not_null == 0, default)
                    })
                    .collect(),
            ))
        }
        Backend::ClickHouse(client) => {
            let found_schema = match schema.map(str::trim).filter(|s| !s.is_empty()) {
                Some(schema) => schema.to_string(),
                None => client.database.clone(),
            };
            let result = client
                .query(&format!(
                    "SELECT name, type, if(type LIKE 'Nullable%', 'YES', 'NO'), default_expression
                     FROM system.columns
                     WHERE table = {} AND database = {}
                     ORDER BY position",
                    escape_literal(table),
                    escape_literal(&found_schema)
                ))
                .await?;

            if result.rows.is_empty() {
                return Err(AppError::BadRequest(format!(
                    "Tabel \"{table}\" tidak ditemukan."
                )));
            }

            Ok((
                found_schema,
                result
                    .rows
                    .iter()
                    .map(|row| {
                        (
                            cell_text(row, 0),
                            cell_text(row, 1),
                            cell_text(row, 2).eq_ignore_ascii_case("YES"),
                            cell_opt_text(row, 3),
                        )
                    })
                    .collect(),
            ))
        }
        Backend::SqlServer(client) => {
            let mut lock = client.lock().await;
            let found_schema = match schema.map(str::trim).filter(|s| !s.is_empty()) {
                Some(schema) => schema.to_string(),
                None => Driver::SqlServer.default_schema().unwrap_or("dbo").to_string(),
            };
            let result = lock
                .query(&format!(
                    "SELECT c.name AS column_name,
                            TYPE_NAME(c.user_type_id) AS data_type,
                            CASE c.is_nullable WHEN 1 THEN 'YES' ELSE 'NO' END AS is_nullable,
                            OBJECT_DEFINITION(c.default_object_id) AS column_default
                     FROM sys.columns c
                     INNER JOIN sys.tables t ON c.object_id = t.object_id
                     INNER JOIN sys.schemas s ON t.schema_id = s.schema_id
                     WHERE t.name = {0} AND s.name = {1}
                     ORDER BY c.column_id",
                    escape_literal(table),
                    escape_literal(&found_schema)
                ))
                .await?;

            if result.rows.is_empty() {
                return Err(AppError::BadRequest(format!(
                    "Tabel \"{table}\" tidak ditemukan."
                )));
            }

            Ok((
                found_schema,
                result
                    .rows
                    .iter()
                    .map(|row| {
                        (
                            cell_text(row, 0),
                            cell_text(row, 1),
                            cell_text(row, 2).eq_ignore_ascii_case("YES"),
                            cell_opt_text(row, 3),
                        )
                    })
                    .collect(),
            ))
        }
    }
}

/// Schema tempat sebuah tabel benar-benar berada pada PostgreSQL.
async fn resolve_postgres_schema(
    pool: &PgPool,
    schema: Option<&str>,
    table: &str,
) -> Result<String, AppError> {
    let candidates: Vec<(String,)> = match schema.map(str::trim).filter(|s| !s.is_empty()) {
        Some(schema) => {
            sqlx::query_as(
                "SELECT table_schema FROM information_schema.tables
                 WHERE table_name = $1 AND table_schema = $2
                 LIMIT 1",
            )
            .bind(table)
            .bind(schema)
            .fetch_all(pool)
            .await?
        }
        None => {
            sqlx::query_as(
                "SELECT table_schema FROM information_schema.tables
                 WHERE table_name = $1
                   AND table_schema NOT IN ('pg_catalog','information_schema','pg_toast')
                 ORDER BY CASE table_schema WHEN 'public' THEN 0 ELSE 1 END, table_schema
                 LIMIT 1",
            )
            .bind(table)
            .fetch_all(pool)
            .await?
        }
    };

    candidates
        .into_iter()
        .map(|(schema,)| schema)
        .next()
        .ok_or_else(|| AppError::BadRequest(format!("Tabel \"{table}\" tidak ditemukan.")))
}

async fn current_mysql_schema(pool: &MySqlPool) -> Result<String, AppError> {
    // `DATABASE()` bisa dilaporkan sebagai biner pada MySQL 8, jadi di-`CAST`.
    let (name,): (Option<String>,) = sqlx::query_as("SELECT CAST(DATABASE() AS CHAR)")
        .fetch_one(pool)
        .await?;
    Ok(name.unwrap_or_default())
}

// ---------------------------------------------------------------------------
// Eksekusi kueri
// ---------------------------------------------------------------------------

/// Menjalankan kueri baca dan mengembalikan hasil yang seragam.
///
/// Nilai uang dan pecahan diubah menjadi angka pecahan, sedangkan tipe lain yang
/// tidak dapat dibaca langsung diubah menjadi teks supaya isinya tidak hilang.
pub async fn run_sql(
    backend: &Backend,
    sql: &str,
    max_rows: u32,
) -> Result<Tabular, AppError> {
    match backend {
        Backend::Postgres(pool) => run_postgres(pool, sql, max_rows).await,
        Backend::MySql(pool) => run_mysql(pool, sql, max_rows).await,
        Backend::Sqlite(pool) => run_sqlite(pool, sql, max_rows).await,
        Backend::ClickHouse(client) => client.run_select(sql, max_rows).await,
        Backend::SqlServer(client) => {
            let mut lock = client.lock().await;
            lock.run_select(sql, max_rows).await
        }
    }
}

async fn run_postgres(pool: &PgPool, sql: &str, max_rows: u32) -> Result<Tabular, AppError> {
    let wrapped = format!("SELECT * FROM ({sql}) AS ai_result LIMIT {max_rows}");

    // Satu koneksi dipakai untuk membaca tipe kolom lalu mengambil barisnya agar
    // tipe yang terlihat benar-benar sama dengan yang dikembalikan.
    let mut conn = pool
        .acquire()
        .await
        .map_err(|e| AppError::BadRequest(format!("Query gagal: {e}")))?;

    // Tipe kolom dibaca lebih dulu. Tanpa ini, kolom NUMERIC (uang) gagal didekode
    // dan tampil kosong, padahal angkanya ada.
    let described = conn
        .describe(wrapped.as_str())
        .await
        .map_err(|e| AppError::BadRequest(format!("Query gagal: {e}")))?;

    let plan: Vec<ColumnMeta> = described
        .columns()
        .iter()
        .map(|c| ColumnMeta {
            name: c.name().to_string(),
            type_name: c.type_info().name().to_string(),
        })
        .collect();

    if plan.is_empty() {
        return Ok(Tabular::default());
    }

    let projections: Vec<String> = plan
        .iter()
        .map(|column| {
            let ident = quote_double(&column.name);
            let kind = column.type_name.as_str();
            if is_decimal_type(kind) {
                format!("CAST({ident} AS float8) AS {ident}")
            } else if pg_supported(kind) {
                ident
            } else {
                // Tipe lain (tanggal khusus, enumerasi, larik, bytea) ditampilkan
                // sebagai teks supaya isinya tidak hilang.
                format!("CAST({ident} AS text) AS {ident}")
            }
        })
        .collect();

    let projected = format!(
        "SELECT {} FROM ({sql}) AS ai_result LIMIT {max_rows}",
        projections.join(", ")
    );

    let rows: Vec<PgRow> = sqlx::query(&projected)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| AppError::BadRequest(format!("Query gagal: {e}")))?;

    let columns: Vec<String> = plan.iter().map(|c| c.name.clone()).collect();
    let types: Vec<String> = plan.iter().map(|c| c.type_name.clone()).collect();

    let mut data: Vec<Vec<Value>> = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut cells = Vec::with_capacity(columns.len());
        for index in 0..row.columns().len() {
            cells.push(pg_cell(row, index));
        }
        data.push(cells);
    }

    Ok(Tabular {
        columns,
        types,
        rows: data,
    })
}

fn pg_cell(row: &PgRow, index: usize) -> Value {
    let raw = match row.try_get_raw(index) {
        Ok(raw) => raw,
        Err(_) => return Value::Null,
    };
    if raw.is_null() {
        return Value::Null;
    }

    let type_name = raw.type_info().name().to_string();
    let cell = match type_name.as_str() {
        "INT2" => row.try_get::<i16, _>(index).map(|v| json!(v)),
        "INT4" => row.try_get::<i32, _>(index).map(|v| json!(v)),
        "INT8" => row.try_get::<i64, _>(index).map(|v| json!(v)),
        "FLOAT4" => row.try_get::<f32, _>(index).map(|v| json!(v)),
        "FLOAT8" => row.try_get::<f64, _>(index).map(|v| json!(v)),
        "BOOL" => row.try_get::<bool, _>(index).map(|v| json!(v)),
        "DATE" | "TIMESTAMP" | "TIMESTAMPTZ" => row
            .try_get::<chrono::NaiveDateTime, _>(index)
            .map(|v| json!(v.to_string()))
            .or_else(|_| {
                row.try_get::<chrono::NaiveDate, _>(index)
                    .map(|v| json!(v.to_string()))
            })
            .or_else(|_| {
                row.try_get::<chrono::DateTime<chrono::Utc>, _>(index)
                    .map(|v| json!(v.to_rfc3339()))
            })
            .or_else(|_| row.try_get::<String, _>(index).map(|v| json!(v))),
        _ => row.try_get::<String, _>(index).map(|v| json!(v)),
    };

    cell.unwrap_or(Value::Null)
}

async fn run_mysql(pool: &MySqlPool, sql: &str, max_rows: u32) -> Result<Tabular, AppError> {
    let wrapped = format!("SELECT * FROM ({sql}) AS ai_result LIMIT {max_rows}");

    let mut conn = pool
        .acquire()
        .await
        .map_err(|e| AppError::BadRequest(format!("Query gagal: {e}")))?;

    let described = conn
        .describe(wrapped.as_str())
        .await
        .map_err(|e| AppError::BadRequest(format!("Query gagal: {e}")))?;

    let plan: Vec<ColumnMeta> = described
        .columns()
        .iter()
        .map(|c| ColumnMeta {
            name: c.name().to_string(),
            type_name: c.type_info().name().to_string(),
        })
        .collect();

    if plan.is_empty() {
        return Ok(Tabular::default());
    }

    // Kolom yang tipenya tidak bisa dipetakan langsung diubah menjadi teks, dan
    // kolom uang menjadi pecahan, supaya pembacaan nilai tidak gagal.
    let projections: Vec<String> = plan
        .iter()
        .map(|column| {
            let ident = quote_backtick(&column.name);
            let kind = column.type_name.to_uppercase();
            if is_decimal_type(&kind) {
                format!("CAST({ident} AS DOUBLE) AS {ident}")
            } else if mysql_supported(&kind) {
                ident
            } else {
                format!("CAST({ident} AS CHAR) AS {ident}")
            }
        })
        .collect();

    let projected = format!(
        "SELECT {} FROM ({sql}) AS ai_result LIMIT {max_rows}",
        projections.join(", ")
    );

    let rows: Vec<MySqlRow> = sqlx::query(&projected)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| AppError::BadRequest(format!("Query gagal: {e}")))?;

    let columns: Vec<String> = plan.iter().map(|c| c.name.clone()).collect();
    let types: Vec<String> = plan.iter().map(|c| c.type_name.clone()).collect();

    let mut data: Vec<Vec<Value>> = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut cells = Vec::with_capacity(columns.len());
        for index in 0..row.columns().len() {
            cells.push(mysql_cell(row, index));
        }
        data.push(cells);
    }

    Ok(Tabular {
        columns,
        types,
        rows: data,
    })
}

fn mysql_cell(row: &MySqlRow, index: usize) -> Value {
    let raw = match row.try_get_raw(index) {
        Ok(raw) => raw,
        Err(_) => return Value::Null,
    };
    if raw.is_null() {
        return Value::Null;
    }

    let type_name = raw.type_info().name().to_uppercase();
    let cell = match type_name.as_str() {
        "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" | "YEAR" => {
            row.try_get::<i64, _>(index).map(|v| json!(v))
        }
        "FLOAT" | "DOUBLE" => row.try_get::<f64, _>(index).map(|v| json!(v)),
        "BOOLEAN" => row.try_get::<bool, _>(index).map(|v| json!(v)),
        "DATE" => row
            .try_get::<chrono::NaiveDate, _>(index)
            .map(|v| json!(v.to_string())),
        "DATETIME" | "TIMESTAMP" => row
            .try_get::<chrono::NaiveDateTime, _>(index)
            .map(|v| json!(v.to_string())),
        "TIME" => row
            .try_get::<chrono::NaiveTime, _>(index)
            .map(|v| json!(v.to_string())),
        // Sebagian kolom teks pada MySQL 8 dilaporkan sebagai biner, misalnya
        // `version()` dan sebagian `information_schema`. Isinya tetap teks, jadi
        // dibaca sebagai bytes lalu diubah ke UTF-8 agar tidak hilang.
        "VARBINARY" | "BINARY" | "BLOB" | "TINYBLOB" | "MEDIUMBLOB" | "LONGBLOB"
        | "GEOMETRY" | "BIT" => row
            .try_get::<Vec<u8>, _>(index)
            .map(|bytes| json!(String::from_utf8_lossy(&bytes).to_string()))
            .or_else(|_| row.try_get::<String, _>(index).map(|v| json!(v))),
        _ => row.try_get::<String, _>(index).map(|v| json!(v)),
    };

    cell.unwrap_or_else(|_| {
        // Jaring pengaman terakhir: apa pun tipenya, coba baca sebagai bytes.
        row.try_get::<Vec<u8>, _>(index)
            .map(|bytes| json!(String::from_utf8_lossy(&bytes).to_string()))
            .unwrap_or(Value::Null)
    })
}

async fn run_sqlite(pool: &SqlitePool, sql: &str, max_rows: u32) -> Result<Tabular, AppError> {
    // SQLite tidak punya tipe kaku: satu kolom bisa berisi angka dan teks.
    // Nilai dibaca apa adanya, lalu dikonversi menurut isinya.
    let projected = format!("SELECT * FROM ({sql}) AS ai_result LIMIT {max_rows}");

    let rows: Vec<SqliteRow> = sqlx::query(&projected)
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::BadRequest(format!("Query gagal: {e}")))?;

    let columns: Vec<String> = match rows.first() {
        Some(row) => row
            .columns()
            .iter()
            .map(|c| c.name().to_string())
            .collect(),
        None => {
            // Tidak ada baris: kolom diambil dari keterangan kueri.
            let mut conn = pool
                .acquire()
                .await
                .map_err(|e| AppError::BadRequest(format!("Query gagal: {e}")))?;
            let described = conn
                .describe(projected.as_str())
                .await
                .map_err(|e| AppError::BadRequest(format!("Query gagal: {e}")))?;
            described
                .columns()
                .iter()
                .map(|c| c.name().to_string())
                .collect()
        }
    };

    let mut data: Vec<Vec<Value>> = Vec::with_capacity(rows.len());
    let mut types: Vec<String> = Vec::new();

    for row in &rows {
        let mut cells = Vec::with_capacity(columns.len());
        for index in 0..row.columns().len() {
            let raw = match row.try_get_raw(index) {
                Ok(raw) => raw,
                Err(_) => {
                    cells.push(Value::Null);
                    continue;
                }
            };
            if raw.is_null() {
                cells.push(Value::Null);
                continue;
            }

            let kind = raw.type_info().name().to_uppercase();
            let cell = if kind.contains("INT") {
                row.try_get::<i64, _>(index)
                    .map(|v| json!(v))
                    .or_else(|_| row.try_get::<String, _>(index).map(|v| json!(v)))
            } else if kind.contains("REAL") || kind.contains("FLOA") || kind.contains("DOUB") {
                row.try_get::<f64, _>(index)
                    .map(|v| json!(v))
                    .or_else(|_| row.try_get::<String, _>(index).map(|v| json!(v)))
            } else if kind.contains("BOOL") {
                row.try_get::<i64, _>(index)
                    .map(|v| json!(v != 0))
                    .or_else(|_| row.try_get::<String, _>(index).map(|v| json!(v)))
            } else {
                // NUMERIC dan tipe lain bisa berisi angka atau teks.
                row.try_get::<String, _>(index)
                    .map(|v| match v.parse::<f64>() {
                        Ok(number) if v.trim() == number.to_string() => json!(number),
                        _ => json!(v),
                    })
                    .or_else(|_| row.try_get::<i64, _>(index).map(|v| json!(v)))
                    .or_else(|_| row.try_get::<f64, _>(index).map(|v| json!(v)))
                    .or_else(|_| {
                        row.try_get::<Vec<u8>, _>(index)
                            .map(|v| json!(String::from_utf8_lossy(&v).to_string()))
                    })
            };

            cells.push(cell.unwrap_or(Value::Null));
        }

        if types.is_empty() {
            types = row
                .columns()
                .iter()
                .map(|c| c.type_info().name().to_string())
                .collect();
        }
        data.push(cells);
    }

    if types.is_empty() {
        types = vec!["text".to_string(); columns.len()];
    }

    Ok(Tabular {
        columns,
        types,
        rows: data,
    })
}

// ---------------------------------------------------------------------------
// ClickHouse melalui HTTP
// ---------------------------------------------------------------------------

impl ClickHouseClient {
    /// Menjalankan kueri dan membaca hasil berformat `JSONCompact`.
    pub async fn query(&self, sql: &str) -> Result<Tabular, AppError> {
        let response = reqwest::Client::new()
            .post(&self.base_url)
            .header("X-ClickHouse-User", &self.user)
            .header("X-ClickHouse-Key", &self.password)
            .query(&[
                ("database", self.database.as_str()),
                ("default_format", "JSONCompact"),
            ])
            .body(sql.to_string())
            .timeout(std::time::Duration::from_secs(60))
            .send()
            .await
            .map_err(|err| {
                // Rantai penyebab dicatat lengkap agar masalah TLS atau DNS bisa
                // ditelusuri; pengguna tetap hanya melihat pesan singkat.
                tracing::error!(
                    error = %err,
                    cause = ?std::error::Error::source(&err),
                    "koneksi ClickHouse gagal"
                );
                AppError::BadRequest(
                    "Sumber data tidak bisa dihubungi. Periksa pengaturan koneksinya.".into(),
                )
            })?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        if !status.is_success() {
            // ClickHouse mengirim pesan kesalahan sebagai teks biasa.
            let message = body.trim();
            let message = if message.is_empty() {
                format!("ClickHouse menolak permintaan ({status}).")
            } else {
                format!("ClickHouse: {message}")
            };
            return Err(AppError::BadRequest(message));
        }

        parse_clickhouse_json(&body)
    }

    /// Menjalankan kueri baca dengan pembatasan jumlah baris.
    pub async fn run_select(&self, sql: &str, max_rows: u32) -> Result<Tabular, AppError> {
        let wrapped = format!("SELECT * FROM ({sql}) AS ai_result LIMIT {max_rows}");
        self.query(&wrapped).await
    }

    /// Uji koneksi sederhana, dipakai admin saat menyimpan sumber data.
    pub async fn ping(&self) -> Result<String, AppError> {
        let result = self.query("SELECT version()").await?;
        Ok(result
            .rows
            .first()
            .map(|row| cell_text(row, 0))
            .unwrap_or_default())
    }
}

fn parse_clickhouse_json(body: &str) -> Result<Tabular, AppError> {
    let parsed: Value = serde_json::from_str(body).map_err(|err| {
        AppError::BadRequest(format!("Jawaban ClickHouse tidak bisa dibaca: {err}"))
    })?;

    let mut columns = Vec::new();
    let mut types = Vec::new();
    if let Some(meta) = parsed.get("meta").and_then(Value::as_array) {
        for item in meta {
            columns.push(
                item.get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            );
            types.push(
                item.get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("String")
                    .to_string(),
            );
        }
    }

    let rows = parsed
        .get("data")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    row.as_array()
                        .map(|cells| cells.iter().map(normalize_cell).collect())
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(Tabular {
        columns,
        types,
        rows,
    })
}

/// Merapikan angka pecahan yang sebenarnya bilangan bulat.
///
/// ClickHouse mengirim `Decimal` dan bilangan bulat besar sebagai angka pecahan,
/// sehingga `11850000` datang sebagai `11850000.0`. Bila ditampilkan apa adanya,
/// nominal rupiah terlihat salah. Angka yang tidak punya pecahan dikembalikan ke
/// bentuk bulat, sedangkan pecahan asli dibiarkan.
fn normalize_cell(value: &Value) -> Value {
    let Some(number) = value.as_f64() else {
        return value.clone();
    };

    // Batas aman agar pembulatan tidak mengubah angka besar yang sudah tidak
    // presisi sebagai `f64`.
    if number.fract() != 0.0 || number.abs() >= 9_007_199_254_740_992.0 {
        return value.clone();
    }

    match i64::try_from(number as i128) {
        Ok(whole) => Value::from(whole),
        Err(_) => value.clone(),
    }
}

// ---------------------------------------------------------------------------
// Pembantu
// ---------------------------------------------------------------------------

/// Tipe pecahan/uang yang perlu diubah agar dapat ditampilkan sebagai angka.
pub fn is_decimal_type(type_name: &str) -> bool {
    matches!(
        type_name.to_uppercase().as_str(),
        "NUMERIC" | "MONEY" | "DECIMAL" | "NEWDECIMAL" | "SMALLMONEY" | "DECIMAL128" | "DECIMAL256"
    )
}

/// Tipe PostgreSQL yang bisa dibaca langsung tanpa perlakuan khusus.
fn pg_supported(type_name: &str) -> bool {
    matches!(
        type_name,
        "INT2"
            | "INT4"
            | "INT8"
            | "FLOAT4"
            | "FLOAT8"
            | "BOOL"
            | "TEXT"
            | "VARCHAR"
            | "BPCHAR"
            | "NAME"
            | "DATE"
            | "TIMESTAMP"
            | "TIMESTAMPTZ"
    )
}

/// Tipe MySQL yang bisa dibaca langsung tanpa perlakuan khusus.
fn mysql_supported(type_name: &str) -> bool {
    matches!(
        type_name.to_uppercase().as_str(),
        "TINYINT"
            | "SMALLINT"
            | "MEDIUMINT"
            | "INT"
            | "BIGINT"
            | "YEAR"
            | "FLOAT"
            | "DOUBLE"
            | "BOOLEAN"
            | "VARCHAR"
            | "CHAR"
            | "TEXT"
            | "TINYTEXT"
            | "MEDIUMTEXT"
            | "LONGTEXT"
            | "DATE"
            | "DATETIME"
            | "TIMESTAMP"
            | "TIME"
    )
}

/// Schema sistem yang tidak perlu ditampilkan ke pengguna.
fn is_system_schema(schema: &str) -> bool {
    matches!(
        schema.to_lowercase().as_str(),
        "system" | "information_schema" | "pg_catalog" | "pg_toast" | "sys"
            | "mysql" | "performance_schema"
    )
}

/// Membaca satu sel sebagai teks, untuk hasil kueri yang tipenya bebas.
fn cell_text(row: &[Value], index: usize) -> String {
    match row.get(index) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn cell_opt_text(row: &[Value], index: usize) -> Option<String> {
    match row.get(index) {
        Some(Value::Null) | None => None,
        Some(_) => {
            let text = cell_text(row, index);
            (!text.is_empty()).then_some(text)
        }
    }
}

/// Mengutip pengenal dengan tanda kutip ganda (PostgreSQL, SQLite, SQL Server).
pub fn quote_double(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Mengutip pengenal dengan tanda kutip terbalik (MySQL, ClickHouse).
pub fn quote_backtick(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

fn quote_sqlite(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Mengubah teks menjadi literal SQL yang aman.
pub fn escape_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// Keterangan versi server, dipakai pada halaman admin.
///
/// Kueri versi sengaja tidak lewat pembungkus hasil, karena `SELECT version()`
/// pada ClickHouse dan SQL Server tidak bisa dibungkus dengan cara yang sama.
pub async fn server_version(backend: &Backend, driver: Driver) -> Result<String, AppError> {
    match backend {
        Backend::ClickHouse(client) => return client.ping().await,
        Backend::SqlServer(client) => return client.lock().await.ping().await,
        _ => {}
    }

    let sql = match driver {
        Driver::Postgres | Driver::MySql => "SELECT version()",
        Driver::Sqlite => "SELECT sqlite_version()",
        Driver::SqlServer | Driver::ClickHouse => unreachable!("ditangani di atas"),
    };

    let result = run_sql(backend, sql, 1).await?;
    Ok(result
        .rows
        .first()
        .map(|row| cell_text(row, 0))
        .unwrap_or_default())
}

/// Mengubah hasil tabel menjadi bentuk JSON yang dipakai jawaban chat.
pub fn to_json(result: &Tabular) -> Value {
    let mut map = Map::new();
    map.insert("columns".into(), json!(result.columns));
    map.insert("rows".into(), json!(result.rows));
    map.insert("row_count".into(), json!(result.rows.len()));
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_dikenali_dari_nama_laravel() {
        assert_eq!(Driver::parse("pgsql"), Some(Driver::Postgres));
        assert_eq!(Driver::parse("mariadb"), Some(Driver::MySql));
        assert_eq!(Driver::parse("sqlsrv"), Some(Driver::SqlServer));
        assert_eq!(Driver::parse("clickhouse"), Some(Driver::ClickHouse));
        assert_eq!(Driver::parse("sqlite"), Some(Driver::Sqlite));
        assert_eq!(Driver::parse("oracle"), None);
    }

    #[test]
    fn port_bawaan_sesuai_aplikasi_lama() {
        assert_eq!(Driver::Postgres.default_port(), Some(5432));
        assert_eq!(Driver::MySql.default_port(), Some(3306));
        assert_eq!(Driver::SqlServer.default_port(), Some(1433));
        assert_eq!(Driver::ClickHouse.default_port(), Some(8123));
        assert_eq!(Driver::Sqlite.default_port(), None);
    }

    #[test]
    fn schema_bawaan_sesuai_driver() {
        assert_eq!(Driver::Postgres.default_schema(), Some("public"));
        assert_eq!(Driver::SqlServer.default_schema(), Some("dbo"));
        assert_eq!(Driver::Sqlite.default_schema(), Some("main"));
        // MySQL dan ClickHouse memakai database sebagai schema, jadi tidak punya
        // schema bawaan terpisah.
        assert_eq!(Driver::MySql.default_schema(), None);
        assert_eq!(Driver::ClickHouse.default_schema(), None);
    }

    #[test]
    fn tipe_uang_dikenali() {
        assert!(is_decimal_type("NUMERIC"));
        assert!(is_decimal_type("decimal"));
        assert!(is_decimal_type("NEWDECIMAL"));
        assert!(is_decimal_type("MONEY"));
        assert!(!is_decimal_type("INT4"));
        assert!(!is_decimal_type("VARCHAR"));
    }

    #[test]
    fn pengutipan_aman() {
        assert_eq!(quote_double("a\"b"), "\"a\"\"b\"");
        assert_eq!(quote_backtick("a`b"), "`a``b`");
        assert_eq!(escape_literal("it's"), "'it''s'");
    }

    #[test]
    fn schema_sistem_disaring() {
        assert!(is_system_schema("pg_catalog"));
        assert!(is_system_schema("INFORMATION_SCHEMA"));
        assert!(!is_system_schema("public"));
        assert!(!is_system_schema("sch_mbi"));
    }

    #[test]
    fn angka_bulat_tidak_diberi_pecahan() {
        assert_eq!(normalize_cell(&json!(11850000.0)), json!(11850000));
        assert_eq!(normalize_cell(&json!(-2500.0)), json!(-2500));
        // Pecahan asli dibiarkan agar nominal sen tidak hilang.
        assert_eq!(normalize_cell(&json!(11850000.25)), json!(11850000.25));
        // Teks dan nilai kosong tidak diubah.
        assert_eq!(normalize_cell(&json!("Sembako")), json!("Sembako"));
        assert_eq!(normalize_cell(&Value::Null), Value::Null);
    }

    #[test]
    fn jawaban_clickhouse_dibaca() {
        let body = r#"{"meta":[{"name":"kategori","type":"String"},{"name":"total","type":"Decimal(18,2)"}],
                      "data":[["Sembako",11850000.0],["Minuman",5741000.0]],"rows":2}"#;
        let result = parse_clickhouse_json(body).unwrap();
        assert_eq!(result.columns, vec!["kategori", "total"]);
        assert_eq!(result.rows.len(), 2);
        assert_eq!(cell_text(&result.rows[0], 0), "Sembako");
        assert_eq!(cell_text(&result.rows[0], 1), "11850000");
    }

    #[test]
    fn jawaban_clickhouse_kosong_tetap_terbaca() {
        let result = parse_clickhouse_json(r#"{"meta":[],"data":[],"rows":0}"#).unwrap();
        assert!(result.is_empty());
        assert!(result.rows.is_empty());
    }

    #[test]
    fn json_hasil_tabel_seragam() {
        let result = Tabular {
            columns: vec!["a".into()],
            types: vec!["INT4".into()],
            rows: vec![vec![json!(1)]],
        };
        let value = to_json(&result);
        assert_eq!(value["row_count"], 1);
        assert_eq!(value["columns"][0], "a");
    }
}
