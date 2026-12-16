use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    auth::{hash_api_token, new_api_token, CurrentUser},
    error::AppError,
    state::AppState,
};

/// Baris daftar pengguna: id, nama, email, id peran, nama peran, admin,
/// super admin, waktu dibuat.
type UserListRow = (
    i64,
    String,
    String,
    Option<i32>,
    Option<String>,
    bool,
    bool,
    Option<chrono::NaiveDateTime>,
);

/// Baris daftar koneksi basis data tanpa kolom rahasia.
type DatabaseListRow = (
    i64,
    String,
    String,
    String,
    Option<String>,
    String,
    bool,
    bool,
    Option<chrono::NaiveDateTime>,
    Option<String>,
);

#[derive(Debug, Serialize)]
pub struct Stats {
    pub users: i64,
    pub sessions: i64,
    pub messages: i64,
    pub databases: i64,
    pub ai_models: i64,
}

pub async fn stats(
    axum::extract::State(state): axum::extract::State<AppState>,
    user: CurrentUser,
) -> Result<axum::Json<Stats>, AppError> {
    user.require_admin()?;

    // Satu query: menghindari lima round-trip dan lima pengambilan koneksi pool.
    // Tabel opsional dihitung lewat subquery agar skema parsial tetap terlayani.
    let (users, sessions, messages, databases, ai_models): (i64, i64, i64, i64, i64) =
        sqlx::query_as(
            "SELECT
                (SELECT count(*) FROM users) AS users,
                (SELECT count(*) FROM chat_sessions) AS sessions,
                (SELECT count(*) FROM chat_messages) AS messages,
                (SELECT count(*) FROM database_connections) AS databases,
                (SELECT count(*) FROM ai_models) AS ai_models",
        )
        .fetch_one(&state.db)
        .await?;

    Ok(axum::Json(Stats {
        users,
        sessions,
        messages,
        databases,
        ai_models,
    }))
}

#[derive(Debug, Serialize)]
pub struct UserRow {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub role_id: Option<i32>,
    pub role: Option<String>,
    pub is_admin: bool,
    pub is_super_admin: bool,
    pub created_at: Option<chrono::NaiveDateTime>,
}

#[derive(Debug, Deserialize)]
pub struct UserListQuery {
    pub q: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub async fn list_users(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Query(query): axum::extract::Query<UserListQuery>,
) -> Result<axum::Json<Vec<UserRow>>, AppError> {
    current.require_admin()?;

    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let offset = query.offset.unwrap_or(0).max(0);
    let search = query.q.map(|q| format!("%{}%", q.trim()));

    // Admin biasa hanya melihat akun yang ia tambahkan atau yang ia kelola.
    // Super admin melihat seluruh daftar.
    let rows: Vec<UserListRow> = sqlx::query_as(
        "SELECT u.id, u.name, u.email, u.role, r.name, u.is_admin, u.is_super_admin, u.created_at
         FROM users u
         LEFT JOIN roles r ON r.id = u.role
         WHERE ($1::text IS NULL OR u.name ILIKE $1 OR u.email ILIKE $1)
           AND ($4::bool
                OR u.added_by = $5
                OR EXISTS (SELECT 1 FROM user_managers m
                           WHERE m.user_id = u.id AND m.admin_id = $5))
         ORDER BY u.is_super_admin DESC, u.is_admin DESC, u.name ASC
         LIMIT $2 OFFSET $3",
    )
    .bind(search)
    .bind(limit)
    .bind(offset)
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_all(&state.db)
    .await?;

    Ok(axum::Json(
        rows.into_iter()
            .map(
                |(id, name, email, role_id, role, is_admin, is_super_admin, created_at)| UserRow {
                    id,
                    name,
                    email,
                    role_id,
                    role,
                    is_admin,
                    is_super_admin,
                    created_at,
                },
            )
            .collect(),
    ))
}

#[derive(Debug, Deserialize)]
pub struct CreateUserPayload {
    pub name: String,
    pub email: String,
    pub password: String,
    pub role_id: Option<i32>,
    pub is_admin: Option<bool>,
}

pub async fn create_user(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::Json(payload): axum::Json<CreateUserPayload>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    current.require_admin()?;

    let name = payload.name.trim();
    let email = payload.email.trim().to_lowercase();

    if name.is_empty() {
        return Err(AppError::BadRequest("Nama wajib diisi.".into()));
    }
    if !email.contains('@') || email.len() < 5 {
        return Err(AppError::BadRequest("Format email tidak valid.".into()));
    }
    if payload.password.chars().count() < 8 {
        return Err(AppError::BadRequest("Password minimal 8 karakter.".into()));
    }

    // Hanya super admin yang boleh membuat admin baru.
    let wants_admin = payload.is_admin.unwrap_or(false);
    if wants_admin && !current.is_super_admin {
        return Err(AppError::Forbidden(
            "Hanya super admin yang bisa membuat akun administrator.".into(),
        ));
    }

    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM users WHERE lower(email) = $1")
        .bind(&email)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(AppError::Conflict("Email sudah terdaftar.".into()));
    }

    let hash = crate::auth::hash_password(&payload.password)?;

    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO users (name, email, password, role, is_admin, added_by)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(name)
    .bind(&email)
    .bind(hash)
    .bind(payload.role_id)
    .bind(wants_admin)
    .bind(current.id)
    .fetch_one(&state.db)
    .await?;

    Ok(axum::Json(json!({ "id": id })))
}

#[derive(Debug, Deserialize)]
pub struct UpdateUserPayload {
    pub name: Option<String>,
    pub role_id: Option<i32>,
    pub is_admin: Option<bool>,
    pub password: Option<String>,
}

pub async fn update_user(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
    axum::Json(payload): axum::Json<UpdateUserPayload>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    current.require_admin()?;

    let target: Option<(bool,)> = sqlx::query_as("SELECT is_super_admin FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let (is_super_admin,) =
        target.ok_or_else(|| AppError::NotFound("Pengguna tidak ditemukan.".into()))?;

    if is_super_admin && !current.is_super_admin {
        return Err(AppError::Forbidden(
            "Akun super admin hanya bisa diubah oleh super admin lain.".into(),
        ));
    }

    if let Some(flag) = payload.is_admin {
        if flag != current.is_admin && !current.is_super_admin {
            return Err(AppError::Forbidden(
                "Hanya super admin yang bisa mengubah status administrator.".into(),
            ));
        }
    }

    if let Some(name) = payload.name.as_deref().map(str::trim) {
        if !name.is_empty() {
            sqlx::query("UPDATE users SET name = $1 WHERE id = $2")
                .bind(name)
                .bind(id)
                .execute(&state.db)
                .await?;
        }
    }

    if let Some(role_id) = payload.role_id {
        sqlx::query("UPDATE users SET role = $1 WHERE id = $2")
            .bind(role_id)
            .bind(id)
            .execute(&state.db)
            .await?;
    }

    if let Some(flag) = payload.is_admin {
        sqlx::query("UPDATE users SET is_admin = $1 WHERE id = $2")
            .bind(flag)
            .bind(id)
            .execute(&state.db)
            .await?;
    }

    if let Some(password) = payload.password {
        if password.chars().count() < 8 {
            return Err(AppError::BadRequest("Password minimal 8 karakter.".into()));
        }
        let hash = crate::auth::hash_password(&password)?;
        sqlx::query("UPDATE users SET password = $1 WHERE id = $2")
            .bind(hash)
            .bind(id)
            .execute(&state.db)
            .await?;
    }

    Ok(axum::Json(json!({ "success": true })))
}

pub async fn delete_user(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    current.require_admin()?;

    if id == current.id {
        return Err(AppError::BadRequest(
            "Anda tidak bisa menghapus akun sendiri.".into(),
        ));
    }

    let target: Option<(bool,)> = sqlx::query_as("SELECT is_super_admin FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let (is_super_admin,) =
        target.ok_or_else(|| AppError::NotFound("Pengguna tidak ditemukan.".into()))?;

    if is_super_admin {
        return Err(AppError::Forbidden(
            "Akun super admin tidak bisa dihapus.".into(),
        ));
    }

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(axum::Json(json!({ "success": true })))
}

#[derive(Debug, Serialize)]
pub struct RoleRow {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
}

pub async fn list_roles(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
) -> Result<axum::Json<Vec<RoleRow>>, AppError> {
    current.require_admin()?;

    let rows: Vec<(i64, String, Option<String>)> = sqlx::query_as(
        "SELECT id, name, description FROM roles
         WHERE $1::bool OR added_by = $2
         ORDER BY name",
    )
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_all(&state.db)
    .await?;

    Ok(axum::Json(
        rows.into_iter()
            .map(|(id, name, description)| RoleRow {
                id,
                name,
                description,
            })
            .collect(),
    ))
}

/// Memastikan peran boleh diubah oleh admin yang sedang masuk.
async fn ensure_role_owner(
    state: &AppState,
    current: &CurrentUser,
    role_id: i64,
) -> Result<(), AppError> {
    let row: Option<(Option<i64>,)> = sqlx::query_as("SELECT added_by FROM roles WHERE id = $1")
        .bind(role_id)
        .fetch_optional(&state.db)
        .await?;

    let (added_by,) = row.ok_or_else(|| AppError::NotFound("Peran tidak ditemukan.".into()))?;
    if current.is_super_admin || added_by == Some(current.id) {
        Ok(())
    } else {
        Err(AppError::Forbidden("Anda tidak berwenang atas peran ini.".into()))
    }
}

/// Isian peran baru atau perubahan peran.
#[derive(Debug, Deserialize)]
pub struct RolePayload {
    pub name: String,
    pub description: Option<String>,
}

fn validate_role_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("Nama peran wajib diisi.".into()));
    }
    Ok(name.to_string())
}

pub async fn create_role(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::Json(payload): axum::Json<RolePayload>,
) -> Result<axum::Json<RoleRow>, AppError> {
    current.require_admin()?;

    let name = validate_role_name(&payload.name)?;
    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM roles WHERE name = $1")
        .bind(&name)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(AppError::Conflict("Nama peran sudah dipakai.".into()));
    }

    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty());

    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO roles (name, description, added_by, created_at, updated_at)
         VALUES ($1, $2, $3, now(), now()) RETURNING id",
    )
    .bind(&name)
    .bind(description)
    .bind(current.id)
    .fetch_one(&state.db)
    .await?;

    Ok(axum::Json(RoleRow {
        id,
        name,
        description: description.map(str::to_string),
    }))
}

pub async fn update_role(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
    axum::Json(payload): axum::Json<RolePayload>,
) -> Result<axum::Json<RoleRow>, AppError> {
    current.require_admin()?;
    ensure_role_owner(&state, &current, id).await?;

    let name = validate_role_name(&payload.name)?;
    let other: Option<(i64,)> = sqlx::query_as("SELECT id FROM roles WHERE name = $1 AND id <> $2")
        .bind(&name)
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if other.is_some() {
        return Err(AppError::Conflict("Nama peran sudah dipakai.".into()));
    }

    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty());

    sqlx::query(
        "UPDATE roles SET name = $1, description = $2, updated_at = now() WHERE id = $3",
    )
    .bind(&name)
    .bind(description)
    .bind(id)
    .execute(&state.db)
    .await?;

    Ok(axum::Json(RoleRow {
        id,
        name,
        description: description.map(str::to_string),
    }))
}

pub async fn delete_role(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    current.require_admin()?;
    ensure_role_owner(&state, &current, id).await?;

    // Peran yang masih dipakai pengguna tidak boleh dihapus agar mereka tidak
    // kehilangan akses tanpa disadari.
    let in_use: Option<(i64,)> = sqlx::query_as("SELECT id FROM users WHERE role = $1 LIMIT 1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if in_use.is_some() {
        return Err(AppError::BadRequest(
            "Peran masih dipakai pengguna. Pindahkan pengguna itu ke peran lain dulu.".into(),
        ));
    }

    sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM roles WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(axum::Json(json!({ "success": true })))
}

/// Satu izin tabel pada sebuah peran.
#[derive(Debug, Serialize)]
pub struct RolePermissionRow {
    pub id: i64,
    pub database_code: Option<String>,
    pub schema_name: Option<String>,
    pub table_name: String,
}

pub async fn list_role_permissions(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<Vec<RolePermissionRow>>, AppError> {
    current.require_admin()?;
    ensure_role_owner(&state, &current, id).await?;

    let rows: Vec<(i64, Option<String>, Option<String>, String)> = sqlx::query_as(
        "SELECT id, database_code, schema_name, table_name
         FROM role_permissions
         WHERE role_id = $1
         ORDER BY database_code, schema_name, table_name",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;

    Ok(axum::Json(
        rows.into_iter()
            .map(
                |(id, database_code, schema_name, table_name)| RolePermissionRow {
                    id,
                    database_code,
                    schema_name,
                    table_name,
                },
            )
            .collect(),
    ))
}

#[derive(Debug, Deserialize)]
pub struct PermissionsPayload {
    /// Setiap izin ditulis `database_code|schema_name|table_name`, sama seperti
    /// yang dipilih pada halaman peran aplikasi lama.
    #[serde(default)]
    pub tables: Vec<String>,
}

/// Mengganti seluruh izin sebuah peran.
pub async fn update_role_permissions(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
    axum::Json(payload): axum::Json<PermissionsPayload>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    current.require_admin()?;
    ensure_role_owner(&state, &current, id).await?;

    // Sumber data yang aktif dan boleh dipakai admin ini.
    let sources: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT COALESCE(NULLIF(\"database\", ''), code, ''), schema, driver
         FROM database_connections
         WHERE is_active = true AND ($1::bool OR added_by = $2)
         ORDER BY is_default DESC, id",
    )
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_all(&state.db)
    .await?;

    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;

    for entry in payload.tables {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let parts: Vec<&str> = entry.split('|').map(str::trim).collect();

        let (database_code, schema_name, table_name) = if parts.len() == 3 {
            // Pastikan tabel berasal dari sumber data yang aktif dan boleh dipakai.
            if !sources.iter().any(|(code, _, _)| code == parts[0]) {
                continue;
            }
            (
                parts[0].to_string(),
                Some(parts[1].to_string()),
                parts[2].to_string(),
            )
        } else {
            // Bentuk lama tanpa sumber dan skema: pakai sumber aktif pertama.
            let Some((code, schema, driver)) = sources.first() else {
                continue;
            };
            let schema = schema.clone().unwrap_or_else(|| {
                crate::driver::Driver::parse(driver)
                    .and_then(|d| d.default_schema().map(str::to_string))
                    .unwrap_or_else(|| "public".to_string())
            });
            (code.clone(), Some(schema), parts[0].to_string())
        };

        if table_name.is_empty() {
            continue;
        }

        sqlx::query(
            "INSERT INTO role_permissions (role_id, database_code, schema_name, table_name, created_at, updated_at)
             VALUES ($1, $2, $3, $4, now(), now())",
        )
        .bind(id)
        .bind(&database_code)
        .bind(&schema_name)
        .bind(&table_name)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    Ok(axum::Json(json!({ "success": true })))
}

/// Satu tabel yang bisa dipilih pada pengaturan izin peran.
#[derive(Debug, Serialize)]
pub struct AvailableTable {
    pub database_code: String,
    pub database_name: String,
    pub schema_name: String,
    pub table_name: String,
    pub table_type: String,
}

/// Daftar seluruh tabel dari sumber data aktif yang boleh dipakai admin ini.
pub async fn list_available_tables(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
) -> Result<axum::Json<Vec<AvailableTable>>, AppError> {
    current.require_admin()?;

    let rows: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT id, name, COALESCE(NULLIF(\"database\", ''), code, '')
         FROM database_connections
         WHERE is_active = true AND ($1::bool OR added_by = $2)
         ORDER BY is_default DESC, id",
    )
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_all(&state.db)
    .await?;

    let mut tables: Vec<AvailableTable> = Vec::new();
    for (id, name, code) in rows {
        // Satu sumber data yang gagal dihubungi tidak boleh menggagalkan daftar.
        let source = match crate::datasource::source_by_id(&state, id).await {
            Ok(source) => source,
            Err(err) => {
                tracing::warn!(source = %name, error = ?err, "daftar tabel dilewati");
                continue;
            }
        };
        let found = match crate::driver::tables(&source.backend).await {
            Ok(found) => found,
            Err(err) => {
                tracing::warn!(source = %name, error = ?err, "daftar tabel dilewati");
                continue;
            }
        };
        for (schema, table, table_type) in found {
            tables.push(AvailableTable {
                database_code: code.clone(),
                database_name: name.clone(),
                schema_name: schema,
                table_name: table,
                table_type,
            });
        }
        tracing::debug!(id, source = %name, "tabel tersedia dimuat");
    }

    // Kode sumber data mengikuti aplikasi lama, yaitu nama database. Bila dua
    // koneksi memakai nama database yang sama, izin berlaku untuk keduanya.
    tables.sort_by(|a, b| {
        a.database_code
            .cmp(&b.database_code)
            .then(a.schema_name.cmp(&b.schema_name))
            .then(a.table_name.cmp(&b.table_name))
    });
    tables.dedup_by(|a, b| {
        a.database_code == b.database_code
            && a.schema_name == b.schema_name
            && a.table_name == b.table_name
    });

    Ok(axum::Json(tables))
}

#[derive(Debug, Serialize)]
pub struct DatabaseRow {
    pub id: i64,
    pub name: String,
    pub code: String,
    pub driver: String,
    pub host: Option<String>,
    pub database: String,
    pub is_active: bool,
    pub is_default: bool,
    pub last_tested_at: Option<chrono::NaiveDateTime>,
    pub test_status: Option<String>,
    /// Nama driver yang mudah dibaca, kosong bila driver tidak dikenali.
    pub driver_label: Option<String>,
    /// Apakah driver ini bisa dipakai sistem sekarang.
    pub driver_supported: bool,
}

/// Hasil uji koneksi, dipakai tombol "Uji koneksi" pada halaman admin.
#[derive(Debug, Serialize)]
pub struct TestConnectionResult {
    pub ok: bool,
    pub driver: String,
    pub version: Option<String>,
    pub table_count: Option<usize>,
    pub message: String,
}

impl DatabaseRow {
    fn driver_info(driver: &str) -> (Option<String>, bool) {
        match crate::driver::Driver::parse(driver) {
            Some(known) => (Some(known.label().to_string()), true),
            None => (None, false),
        }
    }
}

pub async fn list_databases(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
) -> Result<axum::Json<Vec<DatabaseRow>>, AppError> {
    current.require_admin()?;

    // Password, kunci SSH, dan opsi koneksi tidak pernah dikirim ke klien.
    let rows: Vec<DatabaseListRow> = sqlx::query_as(
        "SELECT id, name, code, driver, host, database, is_active, is_default,
                last_tested_at, test_status
         FROM database_connections
         WHERE $1::bool OR added_by = $2
         ORDER BY is_default DESC, name ASC",
    )
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_all(&state.db)
    .await?;

    Ok(axum::Json(
        rows.into_iter()
            .map(
                |(
                    id,
                    name,
                    code,
                    driver,
                    host,
                    database,
                    is_active,
                    is_default,
                    last_tested_at,
                    test_status,
                )| {
                    let (driver_label, driver_supported) = DatabaseRow::driver_info(&driver);
                    DatabaseRow {
                        id,
                        name,
                        code,
                        driver,
                        host,
                        database,
                        is_active,
                        is_default,
                        last_tested_at,
                        test_status,
                        driver_label,
                        driver_supported,
                    }
                },
            )
            .collect(),
    ))
}

/// Menguji satu sumber data dan menyimpan hasilnya.
///
/// Endpoint ini memakai jalur koneksi yang sama dengan analisis, jadi bila uji ini
/// berhasil, pertanyaan lewat chat juga akan berhasil.
pub async fn test_connection(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<TestConnectionResult>, AppError> {
    current.require_admin()?;

    let code: Option<(String, String)> = sqlx::query_as(
        "SELECT driver, COALESCE(NULLIF(\"database\", ''), code, '')
         FROM database_connections
         WHERE id = $1 AND ($2::bool OR added_by = $3)",
    )
    .bind(id)
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_optional(&state.db)
    .await?;

    let (driver_name, code) = code.ok_or_else(|| {
        AppError::BadRequest("Sumber data tidak ditemukan atau bukan milik Anda.".into())
    })?;
    tracing::info!(%code, %driver_name, "menguji koneksi sumber data");

    let driver = crate::driver::Driver::parse(&driver_name);
    let outcome = match driver {
        Some(_) => crate::datasource::probe(&state, id).await,
        None => Err(AppError::BadRequest(format!(
            "Driver \"{driver_name}\" belum didukung."
        ))),
    };

    let (ok, message, version, table_count) = match outcome {
        Ok((version, table_count)) => (
            true,
            "Koneksi berhasil.".to_string(),
            Some(version),
            Some(table_count),
        ),
        Err(err) => {
            tracing::warn!(error = ?err, "uji koneksi gagal");
            (false, crate::error::friendly(&err), None, None)
        }
    };

    // Hasil uji disimpan agar daftar sumber data menampilkan status terakhir.
    let status = if ok { "success" } else { "failed" };
    sqlx::query(
        "UPDATE database_connections
         SET last_tested_at = NOW(), test_status = $2, updated_at = NOW()
         WHERE id = $1",
    )
    .bind(id)
    .bind(status)
    .execute(&state.db)
    .await?;

    Ok(axum::Json(TestConnectionResult {
        ok,
        driver: driver.map(|d| d.label().to_string()).unwrap_or(driver_name),
        version,
        table_count,
        message,
    }))
}

#[derive(Debug, Serialize)]
pub struct ModelRow {
    pub id: i64,
    pub model_name: String,
    pub display_name: String,
    pub provider: String,
    pub is_active: bool,
}

pub async fn list_models(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
) -> Result<axum::Json<Vec<ModelRow>>, AppError> {
    // Model AI adalah konfigurasi global; semua admin boleh melihat, hanya super admin
    // yang nanti boleh mengubahnya.
    current.require_admin()?;

    let rows: Vec<(i64, String, String, String, bool)> = sqlx::query_as(
        "SELECT m.id, m.model_name, m.display_name, p.name, m.is_active
         FROM ai_models m JOIN ai_providers p ON p.id = m.provider_id
         ORDER BY p.name, m.display_name",
    )
    .fetch_all(&state.db)
    .await?;

    Ok(axum::Json(
        rows.into_iter()
            .map(
                |(id, model_name, display_name, provider, is_active)| ModelRow {
                    id,
                    model_name,
                    display_name,
                    provider,
                    is_active,
                },
            )
            .collect(),
    ))
}

/// Membuat ulang token MCP untuk pengguna. Nilai mentah hanya dikembalikan sekali;
/// yang tersimpan di database adalah hash SHA-256-nya.
pub async fn regenerate_mcp_token(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    current.require_admin()?;

    let target: Option<(bool,)> = sqlx::query_as("SELECT is_super_admin FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let (is_super_admin,) =
        target.ok_or_else(|| AppError::NotFound("Pengguna tidak ditemukan.".into()))?;

    if is_super_admin && !current.is_super_admin {
        return Err(AppError::Forbidden(
            "Token super admin hanya bisa dibuat ulang oleh super admin lain.".into(),
        ));
    }

    // Tanpa flag `revoke`, token baru menggantikan yang lama secara atomik.
    let raw = new_api_token();
    sqlx::query("UPDATE users SET mcp_api_token = $1, updated_at = now() WHERE id = $2")
        .bind(hash_api_token(&raw))
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(axum::Json(serde_json::json!({
        "success": true,
        "token": raw,
        "note": "Simpan token ini sekarang. Nilainya tidak bisa ditampilkan lagi.",
    })))
}
