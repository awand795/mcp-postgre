//! Endpoint admin untuk aturan penyaring baris (RLS) per pengguna.
//!
//! Mengikuti halaman pengguna aplikasi lama: admin dapat melihat tabel yang
//! diizinkan untuk seorang pengguna, memilih kolom tabel, mencoba aturan lewat
//! pratinjau, menyimpan aturan, dan menyalin aturan dari pengguna lain.

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::rls::{build_where, Rule};
use crate::state::AppState;

/// Periksa apakah admin yang sedang masuk boleh memakai sumber data ini.
async fn ensure_connection_access(
    state: &AppState,
    current: &CurrentUser,
    db_id: i64,
) -> Result<(String, String, Option<i64>), AppError> {
    let row: Option<(String, String, Option<i64>)> = sqlx::query_as(
        "SELECT name, driver, added_by
         FROM database_connections
         WHERE id = $1",
    )
    .bind(db_id)
    .fetch_optional(&state.db)
    .await?;

    let (name, driver, added_by) =
        row.ok_or_else(|| AppError::NotFound("Sumber data tidak ditemukan.".into()))?;

    if !current.is_super_admin && added_by != Some(current.id) {
        return Err(AppError::Forbidden(
            "Sumber data ini bukan milik Anda.".into(),
        ));
    }

    Ok((name, driver, added_by))
}

#[derive(Debug, Serialize)]
pub struct AllowedTable {
    pub db_id: i64,
    pub db_name: String,
    pub db_code: String,
    pub table_name: String,
    pub schema: Option<String>,
    pub rules: Value,
}

/// Daftar tabel yang diizinkan untuk seorang pengguna beserta aturannya.
pub async fn get_table_filters(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(user_id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;
    crate::admin::ensure_user_owner(&state, &current, user_id).await?;

    let role_id: Option<(Option<i32>,)> =
        sqlx::query_as("SELECT role FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?;
    let role_id = match role_id.and_then(|(role,)| role) {
        Some(role) => role,
        None => return Ok(Json(json!({ "tables": [], "filter_count": 0 }))),
    };

    // Izin peran dicocokkan ke koneksi lewat kode database, sama seperti relasi
    // `RolePermission::databaseConnection` pada aplikasi lama.
    let rows: Vec<(String, Option<String>, String, i64, String, Option<i64>)> = sqlx::query_as(
        "SELECT p.table_name, p.schema_name,
                COALESCE(NULLIF(c.\"database\", ''), c.code, ''),
                c.id, c.name, c.added_by
         FROM role_permissions p
         JOIN database_connections c
           ON COALESCE(NULLIF(c.\"database\", ''), c.code, '') = p.database_code
         WHERE p.role_id = $1
         ORDER BY c.name, p.table_name",
    )
    .bind(role_id)
    .fetch_all(&state.db)
    .await?;

    let stored: Vec<(i64, String, Option<String>)> = sqlx::query_as(
        "SELECT database_connection_id, table_name, filter_condition
         FROM user_table_filters
         WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;

    let mut tables: Vec<AllowedTable> = Vec::new();
    let mut filter_count = 0;
    let mut seen: Vec<(i64, String)> = Vec::new();

    for (table_name, schema, db_code, conn_id, conn_name, added_by) in rows {
        if !current.is_super_admin && added_by != Some(current.id) {
            continue;
        }
        if seen.iter().any(|(id, name)| *id == conn_id && *name == table_name) {
            continue;
        }
        seen.push((conn_id, table_name.clone()));

        let rules = stored
            .iter()
            .find(|(connection_id, name, _)| *connection_id == conn_id && *name == table_name)
            .and_then(|(_, _, raw)| raw.as_deref())
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .unwrap_or_else(|| json!([]));

        let has_rules = rules
            .as_array()
            .map(|items| !items.is_empty())
            .unwrap_or(false);
        if has_rules {
            filter_count += 1;
        }

        tables.push(AllowedTable {
            db_id: conn_id,
            db_name: conn_name,
            db_code,
            table_name,
            schema,
            rules,
        });
    }

    Ok(Json(json!({ "tables": tables, "filter_count": filter_count })))
}

#[derive(Debug, Deserialize)]
pub struct ColumnsQuery {
    pub db_id: i64,
    pub table_name: String,
    #[serde(default)]
    pub schema: Option<String>,
}

/// Kolom sebuah tabel, dipakai sebagai pilihan pada penyusun aturan.
pub async fn table_columns(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(query): Query<ColumnsQuery>,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;
    ensure_connection_access(&state, &current, query.db_id).await?;

    let source = crate::datasource::source_by_id(&state, query.db_id).await?;
    let schema = query
        .schema
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty());

    let (_, columns) =
        crate::driver::describe_table(&source.backend, schema, &query.table_name).await?;

    let items: Vec<Value> = columns
        .into_iter()
        .map(|(name, kind, _, _)| json!({ "name": name, "type": kind }))
        .collect();

    Ok(Json(json!({ "columns": items })))
}

#[derive(Debug, Deserialize)]
pub struct PreviewPayload {
    pub db_id: i64,
    pub table_name: String,
    #[serde(default)]
    pub schema: Option<String>,
    #[serde(default)]
    pub rules: Vec<Value>,
}

fn quote_ident(kind: crate::driver::Driver, raw: &str) -> String {
    match kind {
        crate::driver::Driver::MySql => format!("`{}`", raw.replace('`', "``")),
        crate::driver::Driver::SqlServer => format!("[{}]", raw.replace(']', "]]")),
        _ => format!("\"{}\"", raw.replace('"', "\"\"")),
    }
}

fn trim_value(value: &str) -> String {
    value.trim().to_string()
}

/// Pratinjau lima baris pertama dengan aturan yang dibuat admin.
pub async fn preview_filter(
    State(state): State<AppState>,
    current: CurrentUser,
    Json(payload): Json<PreviewPayload>,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;
    ensure_connection_access(&state, &current, payload.db_id).await?;

    let table = payload.table_name.trim();
    if table.is_empty() {
        return Err(AppError::BadRequest("Nama tabel wajib diisi.".into()));
    }

    let source = crate::datasource::source_by_id(&state, payload.db_id).await?;
    let driver = source.driver.unwrap_or(crate::driver::Driver::Postgres);

    let rules: Vec<Rule> = payload.rules.iter().filter_map(Rule::parse).collect();
    let where_clause = build_where(&rules);

    let schema = payload
        .schema
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .or_else(|| driver.default_schema().map(str::to_string));

    let full_table = match driver {
        crate::driver::Driver::MySql => quote_ident(driver, table),
        crate::driver::Driver::Sqlite => quote_ident(driver, table),
        crate::driver::Driver::Postgres | crate::driver::Driver::SqlServer => match schema {
            Some(schema) => format!(
                "{}.{}",
                quote_ident(driver, &schema),
                quote_ident(driver, table)
            ),
            None => quote_ident(driver, table),
        },
        crate::driver::Driver::ClickHouse => quote_ident(driver, table),
    };

    let mut sql = format!("SELECT * FROM {full_table}");
    if !where_clause.is_empty() {
        sql.push_str(&format!(" WHERE {where_clause}"));
    }

    let mut total_sql = format!("SELECT COUNT(*) AS total FROM {full_table}");
    if !where_clause.is_empty() {
        total_sql.push_str(&format!(" WHERE {where_clause}"));
    }

    let preview = crate::driver::run_sql(&source.backend, &sql, 5).await;
    let rows = match preview {
        Ok(result) => result,
        Err(err) => {
            return Ok(Json(json!({
                "success": false,
                "error": crate::error::friendly(&err),
            })));
        }
    };

    let total = match crate::driver::run_sql(&source.backend, &total_sql, 1).await {
        Ok(result) => result
            .rows
            .first()
            .and_then(|row| row.first())
            .map(|cell| match cell {
                Value::Number(number) => number.to_string(),
                Value::String(text) => text.clone(),
                Value::Null => "0".to_string(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| "0".to_string()),
        Err(_) => "0".to_string(),
    };

    let objects: Vec<Value> = rows
        .rows
        .iter()
        .map(|row| {
            let mut map = serde_json::Map::new();
            for (index, column) in rows.columns.iter().enumerate() {
                map.insert(
                    column.clone(),
                    row.get(index).cloned().unwrap_or(Value::Null),
                );
            }
            Value::Object(map)
        })
        .collect();

    let sql_preview = if where_clause.is_empty() {
        String::new()
    } else {
        format!("WHERE {where_clause}")
    };

    Ok(Json(json!({
        "success": true,
        "total": total,
        "columns": rows.columns,
        "rows": objects,
        "sql_preview": sql_preview,
    })))
}

#[derive(Debug, Deserialize)]
pub struct FilterInput {
    pub db_id: i64,
    pub table_name: String,
    #[serde(default)]
    pub rules: Vec<Value>,
}

#[derive(Debug, Deserialize)]
pub struct SaveFiltersPayload {
    #[serde(default)]
    pub filters: Vec<FilterInput>,
}

/// Menyimpan aturan penyaring beberapa tabel untuk seorang pengguna.
pub async fn update_table_filters(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(user_id): Path<i64>,
    Json(payload): Json<SaveFiltersPayload>,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;
    crate::admin::ensure_user_owner(&state, &current, user_id).await?;

    for filter in payload.filters {
        ensure_connection_access(&state, &current, filter.db_id).await?;

        let table_name = trim_value(&filter.table_name);
        if table_name.is_empty() {
            continue;
        }

        let clean: Vec<Value> = filter
            .rules
            .iter()
            .filter_map(Rule::parse)
            .map(|rule| {
                json!({
                    "column": rule.column,
                    "operator": rule.operator,
                    "value": rule.value,
                    "logic": rule.logic,
                })
            })
            .collect();

        if clean.is_empty() {
            sqlx::query(
                "DELETE FROM user_table_filters
                 WHERE user_id = $1 AND database_connection_id = $2 AND table_name = $3",
            )
            .bind(user_id)
            .bind(filter.db_id)
            .bind(&table_name)
            .execute(&state.db)
            .await?;
            continue;
        }

        let encoded = Value::Array(clean).to_string();
        let existing: Option<(i64,)> = sqlx::query_as(
            "SELECT id FROM user_table_filters
             WHERE user_id = $1 AND database_connection_id = $2 AND table_name = $3
             LIMIT 1",
        )
        .bind(user_id)
        .bind(filter.db_id)
        .bind(&table_name)
        .fetch_optional(&state.db)
        .await?;

        match existing {
            Some((id,)) => {
                sqlx::query(
                    "UPDATE user_table_filters
                     SET filter_condition = $2, updated_at = NOW()
                     WHERE id = $1",
                )
                .bind(id)
                .bind(&encoded)
                .execute(&state.db)
                .await?;
            }
            None => {
                sqlx::query(
                    "INSERT INTO user_table_filters
                       (user_id, database_connection_id, table_name, filter_condition, created_at, updated_at)
                     VALUES ($1, $2, $3, $4, NOW(), NOW())",
                )
                .bind(user_id)
                .bind(filter.db_id)
                .bind(&table_name)
                .bind(&encoded)
                .execute(&state.db)
                .await?;
            }
        }
    }

    Ok(Json(json!({ "success": true })))
}

#[derive(Debug, Deserialize)]
pub struct SearchUsersQuery {
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub exclude_id: Option<i64>,
}

/// Pencarian pengguna untuk dialog salin aturan.
pub async fn search_users(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(query): Query<SearchUsersQuery>,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;

    let search = query
        .search
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let pattern = format!("%{search}%");

    let rows: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT id, name, email
         FROM users
         WHERE ($1::bool OR added_by = $2)
           AND ($3::bigint IS NULL OR id <> $3)
           AND ($4 = '%%' OR lower(name) LIKE $4 OR lower(email) LIKE $4)
         ORDER BY name
         LIMIT 5",
    )
    .bind(current.is_super_admin)
    .bind(current.id)
    .bind(query.exclude_id)
    .bind(&pattern)
    .fetch_all(&state.db)
    .await?;

    let items: Vec<Value> = rows
        .into_iter()
        .map(|(id, name, email)| json!({ "id": id, "name": name, "email": email }))
        .collect();

    Ok(Json(json!({ "items": items })))
}

#[derive(Debug, Deserialize)]
pub struct CopyFiltersPayload {
    pub source_user_id: i64,
}

/// Menyalin seluruh aturan dari pengguna sumber ke pengguna tujuan (menimpa).
pub async fn copy_user_filters(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(user_id): Path<i64>,
    Json(payload): Json<CopyFiltersPayload>,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;
    crate::admin::ensure_user_owner(&state, &current, user_id).await?;

    if payload.source_user_id == user_id {
        return Err(AppError::BadRequest(
            "Pengguna sumber tidak boleh sama dengan pengguna tujuan.".into(),
        ));
    }

    let source_name: Option<(String,)> =
        sqlx::query_as("SELECT name FROM users WHERE id = $1")
            .bind(payload.source_user_id)
            .fetch_optional(&state.db)
            .await?;
    let source_name = source_name
        .map(|(name,)| name)
        .ok_or_else(|| AppError::NotFound("Pengguna sumber tidak ditemukan.".into()))?;

    let target_name: Option<(String,)> =
        sqlx::query_as("SELECT name FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?;
    let target_name = target_name
        .map(|(name,)| name)
        .ok_or_else(|| AppError::NotFound("Pengguna tidak ditemukan.".into()))?;

    let source_filters: Vec<(i64, String, Option<String>)> = sqlx::query_as(
        "SELECT database_connection_id, table_name, filter_condition
         FROM user_table_filters
         WHERE user_id = $1",
    )
    .bind(payload.source_user_id)
    .fetch_all(&state.db)
    .await?;

    if source_filters.is_empty() {
        return Err(AppError::BadRequest(format!(
            "Pengguna sumber ({source_name}) tidak memiliki aturan penyaring untuk disalin."
        )));
    }

    let copied = source_filters.len() as i64;

    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM user_table_filters WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    for (connection_id, table_name, condition) in source_filters {
        sqlx::query(
            "INSERT INTO user_table_filters
               (user_id, database_connection_id, table_name, filter_condition, created_at, updated_at)
             VALUES ($1, $2, $3, $4, NOW(), NOW())",
        )
        .bind(user_id)
        .bind(connection_id)
        .bind(&table_name)
        .bind(&condition)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    Ok(Json(json!({
        "success": true,
        "copied": copied,
        "message": format!("{copied} aturan penyaring dari {source_name} berhasil disalin ke {target_name}."),
    })))
}
