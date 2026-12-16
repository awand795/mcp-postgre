//! Pengelolaan sumber data (`database_connections`): tambah, ubah, hapus,
//! uji koneksi, daftar schema, dan pembersihan cache.

use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::CurrentUser;
use crate::datasource::{self, ConnectionRow, CONNECTION_COLUMNS};
use crate::driver::Driver;
use crate::error::AppError;
use crate::state::AppState;

fn encrypt_secret(state: &AppState, plain: &str) -> String {
    let Some(raw_key) = state.config.app_key.as_deref() else {
        tracing::warn!("APP_KEY belum diisi; kredensial disimpan tanpa enkripsi");
        return plain.to_string();
    };
    match crate::crypt::LaravelKey::parse(raw_key) {
        Ok(key) => key.encrypt(plain).unwrap_or_else(|_| plain.to_string()),
        Err(err) => {
            tracing::warn!(%err, "APP_KEY tidak valid; kredensial disimpan tanpa enkripsi");
            plain.to_string()
        }
    }
}

#[derive(Debug, Deserialize, Default)]
pub struct ConnectionInput {
    pub name: Option<String>,
    pub code: Option<String>,
    pub driver: Option<String>,
    pub host: Option<String>,
    pub port: Option<i32>,
    pub database: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub schema: Option<String>,
    pub table_filters: Option<String>,
    pub ssl_mode: Option<String>,
    pub connection_timeout: Option<i32>,
    pub description: Option<String>,
    #[serde(default)]
    pub use_ssh: Option<bool>,
    pub ssh_host: Option<String>,
    pub ssh_port: Option<i32>,
    pub ssh_username: Option<String>,
    pub ssh_auth_type: Option<String>,
    pub ssh_password: Option<String>,
    pub ssh_private_key: Option<String>,
    #[serde(default)]
    pub is_active: Option<bool>,
    #[serde(default)]
    pub is_default: Option<bool>,
    #[serde(default)]
    pub test_only: Option<bool>,
}

fn default_schema(driver: &str, database: &str) -> String {
    match driver {
        "pgsql" => "public".into(),
        "sqlsrv" => "dbo".into(),
        "mysql" | "mariadb" => database.to_string(),
        "sqlite" => "main".into(),
        _ => "public".into(),
    }
}

fn nullable_standard(input: &ConnectionInput, driver: &str) -> bool {
    input.use_ssh.unwrap_or(false) || driver == "sqlite" || driver == "clickhouse"
}

fn apply_defaults(input: &mut ConnectionInput, driver: &str) -> Result<(), AppError> {
    if input.database.as_deref().map(str::trim).unwrap_or("").is_empty() {
        return Err(AppError::BadRequest("Nama database wajib diisi.".into()));
    }

    if input.use_ssh.unwrap_or(false) || driver == "clickhouse" {
        if input.host.as_deref().map(str::trim).unwrap_or("").is_empty() {
            input.host = Some("127.0.0.1".into());
        }
        if input.port.unwrap_or(0) == 0 {
            input.port = Driver::parse(driver).and_then(|d| d.default_port()).map(|p| p as i32);
        }
        if input.username.as_deref().map(str::trim).unwrap_or("").is_empty() {
            input.username = Some(
                match driver {
                    "pgsql" => "postgres",
                    "clickhouse" => "default",
                    _ => "root",
                }
                .into(),
            );
        }
        if input.password.is_none() {
            input.password = Some(String::new());
        }
    }

    if input.schema.as_deref().map(str::trim).unwrap_or("").is_empty() {
        input.schema = Some(default_schema(
            driver,
            input.database.as_deref().unwrap_or(""),
        ));
    }
    if input.connection_timeout.map(|v| v <= 0).unwrap_or(true) {
        input.connection_timeout = Some(30);
    }
    if input.use_ssh.unwrap_or(false) {
        let auth = input.ssh_auth_type.as_deref().unwrap_or("password");
        if auth != "password" && auth != "key" {
            return Err(AppError::BadRequest(
                "Jenis autentikasi SSH harus password atau key.".into(),
            ));
        }
        if input.ssh_host.as_deref().map(str::trim).unwrap_or("").is_empty() {
            return Err(AppError::BadRequest("Host SSH wajib diisi.".into()));
        }
        if input.ssh_username.as_deref().map(str::trim).unwrap_or("").is_empty() {
            return Err(AppError::BadRequest("Nama pengguna SSH wajib diisi.".into()));
        }
        if input.ssh_port.unwrap_or(22) <= 0 {
            input.ssh_port = Some(22);
        }
    }
    Ok(())
}

async fn ensure_owner(state: &AppState, current: &CurrentUser, id: i64) -> Result<ConnectionRow, AppError> {
    let row: Option<ConnectionRow> = sqlx::query_as(&format!(
        "SELECT {CONNECTION_COLUMNS} FROM database_connections WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let row = row.ok_or_else(|| AppError::NotFound("Sumber data tidak ditemukan.".into()))?;
    if !current.is_super_admin && row.added_by != Some(current.id) {
        return Err(AppError::Forbidden("Sumber data ini bukan milik Anda.".into()));
    }
    Ok(row)
}

fn to_connection_row(id: i64, input: &ConnectionInput, added_by: Option<i64>, password: String, ssh_password: Option<String>, ssh_private_key: Option<String>) -> ConnectionRow {
    ConnectionRow {
        id,
        name: input.name.clone().unwrap_or_default().trim().to_string(),
        code: input.code.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string),
        driver: input.driver.clone().unwrap_or_default(),
        host: input.host.clone(),
        port: input.port,
        database: input.database.clone(),
        username: input.username.clone(),
        password: Some(password),
        schema: input.schema.clone(),
        added_by,
        ssl_mode: input.ssl_mode.clone(),
        connection_timeout: input.connection_timeout,
        use_ssh: Some(input.use_ssh.unwrap_or(false)),
        ssh_host: input.ssh_host.clone(),
        ssh_port: input.ssh_port,
        ssh_username: input.ssh_username.clone(),
        ssh_auth_type: input.ssh_auth_type.clone(),
        ssh_password,
        ssh_private_key,
        table_filters: input.table_filters.clone(),
        description: input.description.clone(),
    }
}

/// Memberi hak akses seluruh tabel kepada peran Super Admin dan membersihkan
/// izin tabel yang sudah tidak ada / terfilter.
async fn sync_role_permissions(
    state: &AppState,
    db_id: i64,
    db_code: &str,
    table_filters: Option<&str>,
) -> Result<(), AppError> {
    let source = match datasource::source_by_id(state, db_id).await {
        Ok(source) => source,
        Err(err) => {
            tracing::warn!(?err, "gagal membaca tabel untuk sinkronisasi izin peran");
            return Ok(());
        }
    };
    let patterns: Vec<regex::Regex> = table_filters
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter_map(|line| regex::Regex::new(&format!("(?i){line}")).ok())
        .collect();
    let tables: Vec<(String, String)> = match crate::driver::tables(&source.backend).await {
        Ok(rows) => rows
            .into_iter()
            .filter(|(_, table, _)| !patterns.iter().any(|pattern| pattern.is_match(table)))
            .map(|(schema, table, _)| (schema, table))
            .collect(),
        Err(err) => {
            tracing::warn!(?err, "gagal membaca daftar tabel");
            return Ok(());
        }
    };

    let codes: Vec<String> = [db_code.to_string(), source.code.clone()]
        .into_iter()
        .filter(|code| !code.is_empty())
        .collect();
    for code in &codes {
        let existing: Vec<(i64, Option<String>, Option<String>, String)> = sqlx::query_as(
            "SELECT id, database_code, schema_name, table_name
             FROM role_permissions WHERE database_code = $1",
        )
        .bind(code)
        .fetch_all(&state.db)
        .await?;
        for (id, _, schema, table) in existing {
            let schema = schema.unwrap_or_default();
            let still_valid = tables
                .iter()
                .any(|(s, t)| *s == schema && *t == table);
            if !still_valid {
                let _ = sqlx::query("DELETE FROM role_permissions WHERE id = $1")
                    .bind(id)
                    .execute(&state.db)
                    .await;
            }
        }
    }

    let super_roles: Vec<(i64,)> = sqlx::query_as(
        "SELECT id FROM roles
         WHERE lower(name) IN ('super admin', 'superadmin') OR id = 3",
    )
    .fetch_all(&state.db)
    .await?;
    for (role_id,) in super_roles {
        for (schema, table) in &tables {
            let exists: Option<(i64,)> = sqlx::query_as(
                "SELECT id FROM role_permissions
                 WHERE role_id = $1 AND database_code = $2
                   AND COALESCE(schema_name, '') = COALESCE($3, '')
                   AND table_name = $4
                 LIMIT 1",
            )
            .bind(role_id)
            .bind(db_code)
            .bind(schema)
            .bind(table)
            .fetch_optional(&state.db)
            .await?;
            if exists.is_none() {
                let _ = sqlx::query(
                    "INSERT INTO role_permissions
                       (role_id, database_code, schema_name, table_name, created_at, updated_at)
                     VALUES ($1, $2, $3, $4, now(), now())",
                )
                .bind(role_id)
                .bind(db_code)
                .bind(schema)
                .bind(table)
                .execute(&state.db)
                .await;
            }
        }
    }
    Ok(())
}

/// `POST /admin/databases`
pub async fn create_database(
    State(state): State<AppState>,
    current: CurrentUser,
    Json(mut input): Json<ConnectionInput>,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;

    let name = input.name.clone().unwrap_or_default().trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("Nama sumber data wajib diisi.".into()));
    }
    let code = input
        .code
        .clone()
        .unwrap_or_default()
        .trim()
        .to_string();
    if code.is_empty() {
        return Err(AppError::BadRequest("Kode sumber data wajib diisi.".into()));
    }
    if !code
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(AppError::BadRequest(
            "Kode hanya boleh huruf, angka, garis bawah, dan tanda hubung.".into(),
        ));
    }
    let driver_name = input.driver.clone().unwrap_or_default().to_lowercase();
    if Driver::parse(&driver_name).is_none() {
        return Err(AppError::BadRequest(
            "Driver tidak dikenali. Pilihan: pgsql, mysql, mariadb, sqlsrv, sqlite, clickhouse."
                .into(),
        ));
    }
    apply_defaults(&mut input, &driver_name)?;

    let unique: Option<(i64,)> = sqlx::query_as(
        "SELECT id FROM database_connections WHERE name = $1 OR code = $2 LIMIT 1",
    )
    .bind(&name)
    .bind(&code)
    .fetch_optional(&state.db)
    .await?;
    if unique.is_some() {
        return Err(AppError::BadRequest(
            "Nama atau kode sumber data sudah dipakai.".into(),
        ));
    }

    let nullable = nullable_standard(&input, &driver_name);
    if (input.host.as_deref().map(str::trim).unwrap_or("").is_empty()
        || input.port.unwrap_or(0) <= 0)
        && !nullable
    {
        return Err(AppError::BadRequest(
            "Host dan port wajib diisi untuk driver ini.".into(),
        ));
    }
    if input.password.as_deref().unwrap_or("").is_empty() && !nullable {
        return Err(AppError::BadRequest("Kata sandi wajib diisi untuk driver ini.".into()));
    }

    input.name = Some(name.clone());
    input.code = Some(code.clone());
    input.driver = Some(driver_name.clone());

    let password_plain = input.password.clone().unwrap_or_default();
    let password_enc = if password_plain.is_empty() {
        String::new()
    } else {
        encrypt_secret(&state, &password_plain)
    };
    let ssh_password_enc = input
        .ssh_password
        .as_deref()
        .filter(|v| !v.is_empty())
        .map(|v| encrypt_secret(&state, v));
    let ssh_key_enc = input
        .ssh_private_key
        .as_deref()
        .filter(|v| !v.is_empty())
        .map(|v| encrypt_secret(&state, v));

    let is_default = input.is_default.unwrap_or(false);
    if is_default {
        sqlx::query("UPDATE database_connections SET is_default = false")
            .execute(&state.db)
            .await?;
    }
    let is_active = input.is_active.unwrap_or(true);

    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO database_connections
           (added_by, name, code, driver, host, port, \"database\", username, password, schema,
            table_filters, ssl_mode, connection_timeout, description, is_active, is_default,
            use_ssh, ssh_host, ssh_port, ssh_username, ssh_auth_type, ssh_password,
            ssh_private_key, created_at, updated_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23, now(), now())
         RETURNING id",
    )
    .bind(current.id)
    .bind(&name)
    .bind(&code)
    .bind(&driver_name)
    .bind(input.host.as_deref().unwrap_or(""))
    .bind(input.port)
    .bind(input.database.as_deref().unwrap_or(""))
    .bind(input.username.as_deref().unwrap_or(""))
    .bind(&password_enc)
    .bind(input.schema.as_deref().unwrap_or("public"))
    .bind(input.table_filters.as_deref())
    .bind(input.ssl_mode.as_deref())
    .bind(input.connection_timeout.or(Some(30)))
    .bind(input.description.as_deref())
    .bind(is_active)
    .bind(is_default)
    .bind(input.use_ssh.unwrap_or(false))
    .bind(input.ssh_host.as_deref())
    .bind(input.ssh_port.or(Some(22)))
    .bind(input.ssh_username.as_deref())
    .bind(input.ssh_auth_type.as_deref().unwrap_or("password"))
    .bind(ssh_password_enc.as_deref())
    .bind(ssh_key_enc.as_deref())
    .fetch_one(&state.db)
    .await?;

    let (ok, message) = match datasource::probe(&state, id).await {
        Ok((version, tables)) => (
            true,
            format!("Koneksi berhasil. Versi {version}, {tables} tabel."),
        ),
        Err(err) => (false, crate::error::friendly(&err)),
    };
    let status = if ok { "success" } else { "failed" };
    let _ = sqlx::query(
        "UPDATE database_connections SET last_tested_at = now(), test_status = $2 WHERE id = $1",
    )
    .bind(id)
    .bind(status)
    .execute(&state.db)
    .await;

    let _ = sync_role_permissions(&state, id, &code, input.table_filters.as_deref()).await;
    datasource::clear_cache(&state).await;

    Ok(Json(json!({
        "success": true,
        "id": id,
        "test": { "ok": ok, "message": message },
        "message": if ok {
            "Database berhasil ditambahkan dan terhubung.".to_string()
        } else {
            format!("Database berhasil ditambahkan, tetapi koneksi gagal: {message}")
        },
    })))
}

/// `PUT /admin/databases/{id}`
pub async fn update_database(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
    Json(mut input): Json<ConnectionInput>,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;
    let existing = ensure_owner(&state, &current, id).await?;

    let name = input
        .name
        .clone()
        .or_else(|| Some(existing.name.clone()))
        .unwrap_or_default()
        .trim()
        .to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("Nama sumber data wajib diisi.".into()));
    }
    let unique: Option<(i64,)> = sqlx::query_as(
        "SELECT id FROM database_connections WHERE name = $1 AND id <> $2 LIMIT 1",
    )
    .bind(&name)
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    if unique.is_some() {
        return Err(AppError::BadRequest("Nama sumber data sudah dipakai.".into()));
    }

    input.name = Some(name);
    input.driver = input.driver.or_else(|| Some(existing.driver.clone()));
    if input.code.is_none() {
        input.code = existing.code.clone();
    }
    if input.host.is_none() {
        input.host = existing.host.clone();
    }
    if input.port.is_none() {
        input.port = existing.port;
    }
    if input.database.is_none() {
        input.database = existing.database.clone();
    }
    if input.username.is_none() {
        input.username = existing.username.clone();
    }
    if input.schema.is_none() {
        input.schema = existing.schema.clone();
    }
    if input.table_filters.is_none() {
        input.table_filters = existing.table_filters.clone();
    }
    if input.ssl_mode.is_none() {
        input.ssl_mode = existing.ssl_mode.clone();
    }
    if input.description.is_none() {
        input.description = existing.description.clone();
    }
    if input.use_ssh.is_none() {
        input.use_ssh = existing.use_ssh;
    }
    if input.ssh_host.is_none() {
        input.ssh_host = existing.ssh_host.clone();
    }
    if input.ssh_port.is_none() {
        input.ssh_port = existing.ssh_port;
    }
    if input.ssh_username.is_none() {
        input.ssh_username = existing.ssh_username.clone();
    }
    if input.ssh_auth_type.is_none() {
        input.ssh_auth_type = existing.ssh_auth_type.clone();
    }
    if input.is_active.is_none() {
        input.is_active = Some(true);
    }
    if input.is_default.is_none() {
        input.is_default = Some(false);
    }

    let driver_name = input
        .driver
        .clone()
        .unwrap_or_default()
        .to_lowercase();
    if Driver::parse(&driver_name).is_none() {
        return Err(AppError::BadRequest("Driver tidak dikenali.".into()));
    }
    apply_defaults(&mut input, &driver_name)?;

    let password_enc = match input.password.as_deref() {
        Some(value) if !value.is_empty() => encrypt_secret(&state, value),
        _ => existing.password.clone().unwrap_or_default(),
    };
    let ssh_password_enc = match input.ssh_password.as_deref() {
        Some(value) if !value.is_empty() => Some(encrypt_secret(&state, value)),
        _ => existing.ssh_password.clone(),
    };
    let ssh_key_enc = match input.ssh_private_key.as_deref() {
        Some(value) if !value.is_empty() => Some(encrypt_secret(&state, value)),
        _ => existing.ssh_private_key.clone(),
    };

    let is_default = input.is_default.unwrap_or(false);
    if is_default {
        sqlx::query("UPDATE database_connections SET is_default = false WHERE id <> $1")
            .bind(id)
            .execute(&state.db)
            .await?;
    }

    datasource::stop_ssh_tunnel(&state, id).await;

    sqlx::query(
        "UPDATE database_connections
         SET name = $2, code = $3, driver = $4, host = $5, port = $6, \"database\" = $7,
             username = $8, password = $9, schema = $10, table_filters = $11,
             ssl_mode = $12, connection_timeout = $13, description = $14,
             is_active = $15, is_default = $16, use_ssh = $17, ssh_host = $18,
             ssh_port = $19, ssh_username = $20, ssh_auth_type = $21,
             ssh_password = $22, ssh_private_key = $23, updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(input.name.as_deref().unwrap_or(""))
    .bind(input.code.as_deref().unwrap_or(""))
    .bind(&driver_name)
    .bind(input.host.as_deref().unwrap_or(""))
    .bind(input.port)
    .bind(input.database.as_deref().unwrap_or(""))
    .bind(input.username.as_deref().unwrap_or(""))
    .bind(&password_enc)
    .bind(input.schema.as_deref().unwrap_or("public"))
    .bind(input.table_filters.as_deref())
    .bind(input.ssl_mode.as_deref())
    .bind(input.connection_timeout.or(Some(30)))
    .bind(input.description.as_deref())
    .bind(input.is_active.unwrap_or(true))
    .bind(is_default)
    .bind(input.use_ssh.unwrap_or(false))
    .bind(input.ssh_host.as_deref())
    .bind(input.ssh_port.or(Some(22)))
    .bind(input.ssh_username.as_deref())
    .bind(input.ssh_auth_type.as_deref().unwrap_or("password"))
    .bind(ssh_password_enc.as_deref())
    .bind(ssh_key_enc.as_deref())
    .execute(&state.db)
    .await?;

    datasource::clear_cache(&state).await;
    if let Some(code) = input.code.as_deref() {
        let _ = sync_role_permissions(&state, id, code, input.table_filters.as_deref()).await;
    }

    Ok(Json(json!({
        "success": true,
        "message": "Sumber data berhasil diperbarui.",
    })))
}

#[derive(Debug, Deserialize)]
pub struct FiltersPayload {
    #[serde(default)]
    pub table_filters: Option<String>,
}

/// `PUT /admin/databases/{id}/filters`
pub async fn update_database_filters(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<FiltersPayload>,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;
    let existing = ensure_owner(&state, &current, id).await?;

    sqlx::query(
        "UPDATE database_connections SET table_filters = $2, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(payload.table_filters.as_deref())
    .execute(&state.db)
    .await?;

    datasource::clear_cache(&state).await;
    let code = existing
        .code
        .clone()
        .or(existing.database.clone())
        .unwrap_or_default();
    let _ = sync_role_permissions(&state, id, &code, payload.table_filters.as_deref()).await;

    Ok(Json(json!({
        "success": true,
        "message": "Penyaring tabel berhasil disimpan.",
    })))
}

/// `DELETE /admin/databases/{id}`
pub async fn delete_database(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;
    let existing = ensure_owner(&state, &current, id).await?;

    let is_default: Option<(bool,)> =
        sqlx::query_as("SELECT is_default FROM database_connections WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    if is_default.map(|(flag,)| flag).unwrap_or(false) {
        return Err(AppError::BadRequest(
            "Tidak bisa menghapus database default.".into(),
        ));
    }

    datasource::stop_ssh_tunnel(&state, id).await;

    let codes: Vec<String> = [existing.database.clone(), existing.code.clone(), Some(existing.name.clone())]
        .into_iter()
        .flatten()
        .filter(|code| !code.is_empty())
        .collect();
    for code in codes {
        sqlx::query("DELETE FROM role_permissions WHERE database_code = $1")
            .bind(code)
            .execute(&state.db)
            .await?;
    }
    sqlx::query("DELETE FROM user_table_filters WHERE database_connection_id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM database_connections WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;

    datasource::clear_cache(&state).await;
    Ok(Json(json!({
        "success": true,
        "message": "Database berhasil dihapus beserta hak akses perannya.",
    })))
}

/// `GET /admin/databases/{id}/schemas`
pub async fn database_schemas(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;
    ensure_owner(&state, &current, id).await?;
    let source = datasource::source_by_id(&state, id).await?;
    let schemas = crate::driver::schemas(&source.backend).await?;
    Ok(Json(json!({ "schemas": schemas })))
}

/// `POST /admin/databases/load-schemas` — menguji koneksi atau mengambil schema
/// dari isian yang belum disimpan.
pub async fn load_schemas(
    State(state): State<AppState>,
    current: CurrentUser,
    Json(mut input): Json<ConnectionInput>,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;

    let driver_name = input.driver.clone().unwrap_or_default().to_lowercase();
    if Driver::parse(&driver_name).is_none() {
        return Err(AppError::BadRequest("Driver tidak dikenali.".into()));
    }
    apply_defaults(&mut input, &driver_name)?;

    let password = input.password.clone().unwrap_or_default();
    let row = to_connection_row(
        0,
        &input,
        Some(current.id),
        password,
        input.ssh_password.clone(),
        input.ssh_private_key.clone(),
    );
    let source = match datasource::build_source(&state, &row, &row.password.clone().unwrap_or_default()).await {
        Ok(source) => source,
        Err(err) => {
            if input.test_only.unwrap_or(false) {
                return Ok(Json(json!({
                    "success": false,
                    "error": crate::error::friendly(&err),
                })));
            }
            return Err(err);
        }
    };

    if input.test_only.unwrap_or(false) {
        let driver = source.driver.unwrap_or(Driver::Postgres);
        let outcome = crate::driver::server_version(&source.backend, driver).await;
        return Ok(match outcome {
            Ok(version) => {
                let count = crate::driver::tables(&source.backend).await.map(|t| t.len()).unwrap_or(0);
                Json(json!({
                    "success": true,
                    "ok": true,
                    "version": version,
                    "table_count": count,
                    "message": "Koneksi berhasil.",
                }))
            }
            Err(err) => Json(json!({
                "success": false,
                "error": crate::error::friendly(&err),
            })),
        });
    }

    let schemas = crate::driver::schemas(&source.backend).await.unwrap_or_default();
    Ok(Json(json!({ "schemas": schemas })))
}

/// `GET /admin/databases/test-all`
pub async fn test_all_connections(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;

    let rows: Vec<(i64, String, String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT id, name, code, driver, host, \"database\"
         FROM database_connections
         WHERE $1::bool OR added_by = $2
         ORDER BY id",
    )
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_all(&state.db)
    .await?;

    let mut results = Vec::new();
    let mut healthy = 0usize;
    for (id, name, code, driver, host, database) in rows {
        let started = std::time::Instant::now();
        let outcome = datasource::probe(&state, id).await;
        let elapsed = started.elapsed().as_millis() as u64;
        let (success, version, error) = match outcome {
            Ok((version, _)) => (true, Some(version), None),
            Err(err) => (false, None, Some(crate::error::friendly(&err))),
        };
        if success {
            healthy += 1;
        }
        let status = if success { "success" } else { "failed" };
        let _ = sqlx::query(
            "UPDATE database_connections
             SET last_tested_at = now(), test_status = $2
             WHERE id = $1",
        )
        .bind(id)
        .bind(status)
        .execute(&state.db)
        .await;
        results.push(json!({
            "id": id,
            "name": name,
            "code": code,
            "driver": driver,
            "host": host,
            "database": database,
            "success": success,
            "version": version,
            "error": error,
            "response_time_ms": elapsed,
            "test_status": status,
        }));
    }

    Ok(Json(json!({
        "total": results.len(),
        "healthy": healthy,
        "unhealthy": results.len().saturating_sub(healthy),
        "databases": results,
    })))
}

/// `POST /admin/cache/clear`
pub async fn clear_cache(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;
    datasource::clear_cache(&state).await;
    Ok(Json(json!({
        "success": true,
        "message": "Cache berhasil dibersihkan.",
    })))
}
