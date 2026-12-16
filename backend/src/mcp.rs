//! Server MCP (`/mcp`): alat baca skema dan kueri untuk klien AI, dibatasi
//! dengan token pribadi pengguna (`mcp_api_token`) dan izin peran (RBAC).

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

use crate::auth::{hash_api_token, CurrentUser};
use crate::driver::Driver;
use crate::error::AppError;
use crate::rbac;
use crate::state::AppState;

fn token_from_headers(headers: &HeaderMap, query: Option<&str>) -> Option<String> {
    if let Some(header) = headers.get(axum::http::header::AUTHORIZATION) {
        if let Ok(raw) = header.to_str() {
            if let Some(token) = raw
                .strip_prefix("Bearer ")
                .or_else(|| raw.strip_prefix("bearer "))
            {
                let token = token.trim();
                if !token.is_empty() {
                    return Some(token.to_string());
                }
            }
        }
    }
    query
        .and_then(|query| {
            query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(key, _)| *key == "token")
                .map(|(_, value)| value.to_string())
        })
        .filter(|value| !value.is_empty())
}

async fn authenticate(state: &AppState, headers: &HeaderMap, query: Option<&str>) -> Result<CurrentUser, AppError> {
    let token = token_from_headers(headers, query)
        .ok_or_else(|| AppError::Unauthorized("Token MCP tidak valid atau user tidak aktif.".into()))?;
    let hashed = hash_api_token(&token);

    let row: Option<(i64, String, String, bool, bool, Option<String>, Option<i32>)> =
        sqlx::query_as(
            "SELECT u.id, u.name, u.email, u.is_admin, u.is_super_admin, r.name, u.role
             FROM users u
             LEFT JOIN roles r ON r.id = u.role
             WHERE u.mcp_api_token = $1
             LIMIT 1",
        )
        .bind(&hashed)
        .fetch_optional(&state.db)
        .await?;

    let (id, name, email, is_admin, is_super_admin, role, role_id) = row
        .ok_or_else(|| AppError::Unauthorized("Token MCP tidak valid atau user tidak aktif.".into()))?;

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

fn quote_ident(kind: Driver, raw: &str) -> String {
    match kind {
        Driver::MySql => format!("`{}`", raw.replace('`', "``")),
        Driver::SqlServer => format!("[{}]", raw.replace(']', "]]")),
        _ => format!("\"{}\"", raw.replace('"', "\"\"")),
    }
}

fn full_table(kind: Driver, schema: &str, table: &str) -> String {
    match kind {
        Driver::MySql => quote_ident(kind, table),
        Driver::Sqlite => quote_ident(kind, table),
        Driver::Postgres | Driver::SqlServer | Driver::ClickHouse => {
            if schema.trim().is_empty() {
                quote_ident(kind, table)
            } else {
                format!(
                    "{}.{}",
                    quote_ident(kind, schema.trim()),
                    quote_ident(kind, table)
                )
            }
        }
    }
}

fn json_rpc_ok(id: Value, result: Value) -> Response {
    Json(json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response()
}

fn json_rpc_error(id: Value, code: i64, message: impl Into<String>) -> Response {
    Json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message.into() }
    }))
    .into_response()
}

fn tool_error(id: Value, message: impl Into<String>) -> Response {
    Json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": [{ "type": "text", "text": message.into() }],
            "isError": true
        }
    }))
    .into_response()
}

fn tool_text(id: Value, value: &Value) -> Response {
    Json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": [{ "type": "text", "text": value.to_string() }],
            "isError": false
        }
    }))
    .into_response()
}

fn tool_list() -> Value {
    json!([
        {
            "name": "get_schema_info",
            "description": "Mendapatkan daftar lengkap database, schema, dan tabel yang diizinkan untuk user ini. WAJIB dipanggil pertama sebelum menulis query SQL.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "justification": { "type": "string", "description": "Alasan singkat memanggil alat ini." }
                }
            }
        },
        {
            "name": "describe_table",
            "description": "Mendapatkan informasi kolom, tipe data, INDEX, dan FOREIGN KEY untuk sebuah tabel. Panggil ini sebelum execute_query untuk mengetahui nama kolom yang tepat.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database_code": { "type": "string" },
                    "schema_name": { "type": "string" },
                    "table_name": { "type": "string" }
                },
                "required": ["database_code", "schema_name", "table_name"]
            }
        },
        {
            "name": "search_schema",
            "description": "Mencari tabel atau kolom berdasarkan kata kunci di semua database yang diizinkan. Gunakan 1 kata pendek saja sebagai keyword.",
            "inputSchema": {
                "type": "object",
                "properties": { "keyword": { "type": "string" } },
                "required": ["keyword"]
            }
        },
        {
            "name": "execute_query",
            "description": "Eksekusi SQL SELECT pada database yang diizinkan. Hanya SELECT yang diperbolehkan. Dukung PostgreSQL, MySQL, MariaDB, SQL Server, SQLite, ClickHouse.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database_code": { "type": "string" },
                    "sql": { "type": "string" },
                    "label": { "type": "string" },
                    "currency_columns": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["database_code", "sql"]
            }
        },
        {
            "name": "get_column_values",
            "description": "Mengambil nilai unik (DISTINCT) dari sebuah kolom tabel fisik (maks 20 nilai). DILARANG digunakan untuk VIEW — gunakan execute_query SELECT DISTINCT sebagai gantinya.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database_code": { "type": "string" },
                    "schema_name": { "type": "string" },
                    "table_name": { "type": "string" },
                    "column_name": { "type": "string" }
                },
                "required": ["database_code", "schema_name", "table_name", "column_name"]
            }
        },
        {
            "name": "get_view_definition",
            "description": "Mendapatkan DDL/logika query di balik sebuah View PostgreSQL/MySQL. Gunakan ini untuk memahami dari tabel mana kolom-kolom VIEW berasal.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database_code": { "type": "string" },
                    "schema_name": { "type": "string" },
                    "view_name": { "type": "string" }
                },
                "required": ["database_code", "schema_name", "view_name"]
            }
        },
        {
            "name": "get_table_preview",
            "description": "Mengambil 5 baris contoh data dari tabel fisik. JANGAN gunakan untuk VIEW atau tabel sangat besar — gunakan execute_query dengan LIMIT 5 sebagai gantinya.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database_code": { "type": "string" },
                    "schema_name": { "type": "string" },
                    "table_name": { "type": "string" }
                },
                "required": ["database_code", "schema_name", "table_name"]
            }
        }
    ])
}

async fn schema_overview(
    state: &AppState,
    user: &CurrentUser,
    permissions: &rbac::Permissions,
) -> Result<Value, AppError> {
    let sources = crate::datasource::active_sources(state).await?;
    let mut databases = serde_json::Map::new();

    for info in sources {
        if !permissions.allows_source(&info.code) {
            continue;
        }
        let source = match crate::datasource::source_for(state, Some(&info.code)).await {
            Ok(source) => source,
            Err(err) => {
                tracing::warn!(code = %info.code, ?err, "MCP: sumber dilewati");
                continue;
            }
        };
        let tables = match crate::datasource::table_names(&source).await {
            Ok(tables) => tables,
            Err(_) => continue,
        };
        let mut per_schema = serde_json::Map::new();
        for full in tables {
            let (schema, table) = full
                .split_once('.')
                .map(|(s, t)| (s.to_string(), t.to_string()))
                .unwrap_or_else(|| ("public".to_string(), full.clone()));
            if !permissions.is_unrestricted()
                && !permissions.allows_table(&info.code, Some(&schema), &table)
            {
                continue;
            }
            per_schema
                .entry(schema.clone())
                .or_insert_with(|| Value::Array(Vec::new()));
            if let Some(Value::Array(list)) = per_schema.get_mut(&schema) {
                if !list.iter().any(|item| item == &Value::String(table.clone())) {
                    list.push(Value::String(table));
                }
            }
        }
        databases.insert(info.code.clone(), Value::Object(per_schema));
    }

    let _ = user;
    Ok(json!({
        "total_databases": databases.len(),
        "databases": databases,
        "instruction": "Gunakan database_code dan schema_name yang EKSAK saat memanggil tool lain. Jangan gunakan \"*\" sebagai schema_name."
    }))
}

fn required_str(args: &Value, key: &str) -> Result<String, AppError> {
    args[key]
        .as_str()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AppError::BadRequest(format!("Parameter {key} wajib diisi.")))
}

async fn source_for_allowed(
    state: &AppState,
    permissions: &rbac::Permissions,
    code: &str,
) -> Result<crate::datasource::Source, AppError> {
    if !permissions.allows_source(code) {
        return Err(AppError::Forbidden(format!(
            "Access denied: You don't have access to database '{code}'."
        )));
    }
    crate::datasource::source_for(state, Some(code)).await
}

async fn call_tool(
    state: &AppState,
    user: &CurrentUser,
    permissions: &rbac::Permissions,
    name: &str,
    args: &Value,
) -> Result<Value, AppError> {
    match name {
        "get_schema_info" => schema_overview(state, user, permissions).await,
        "describe_table" => {
            let code = required_str(args, "database_code")?;
            let schema = required_str(args, "schema_name")?;
            let table = required_str(args, "table_name")?;
            if schema == "*" || table == "*" {
                return Err(AppError::BadRequest(
                    "schema_name dan table_name harus spesifik, bukan '*'.".into(),
                ));
            }
            if !permissions.allows_table(&code, Some(&schema), &table) {
                return Err(AppError::Forbidden("Access denied.".into()));
            }
            let source = source_for_allowed(state, permissions, &code).await?;
            let (found_schema, columns) =
                crate::driver::describe_table(&source.backend, Some(&schema), &table).await?;
            let items: Vec<Value> = columns
                .into_iter()
                .map(|(name, kind, nullable, default)| {
                    json!({
                        "column": name,
                        "name": name,
                        "type": kind,
                        "nullable": if nullable { "YES" } else { "NO" },
                        "default": default,
                    })
                })
                .collect();
            Ok(json!({
                "database": code,
                "schema": found_schema,
                "table": table,
                "columns": items,
            }))
        }
        "search_schema" => {
            let keyword = required_str(args, "keyword")?.to_lowercase();
            let sources = crate::datasource::active_sources(state).await?;
            let mut results = Vec::new();
            for info in sources {
                if !permissions.allows_source(&info.code) {
                    continue;
                }
                let Ok(source) = crate::datasource::source_for(state, Some(&info.code)).await else {
                    continue;
                };
                let Ok(tables) = crate::driver::tables(&source.backend).await else {
                    continue;
                };
                for (schema, table, kind) in tables {
                    if !table.to_lowercase().contains(&keyword) {
                        continue;
                    }
                    if !permissions.is_unrestricted()
                        && !permissions.allows_table(&info.code, Some(&schema), &table)
                    {
                        continue;
                    }
                    results.push(json!({
                        "database": info.code,
                        "schema": schema,
                        "table": table,
                        "type": kind,
                    }));
                }
            }
            Ok(json!({
                "keyword": keyword,
                "total": results.len(),
                "results": results,
            }))
        }
        "execute_query" => {
            let code = required_str(args, "database_code")?;
            let sql = required_str(args, "sql")?;
            let source = source_for_allowed(state, permissions, &code).await?;
            let safe = crate::tools::guard_sql(&sql)?;
            rbac::ensure_sql_in_scope(permissions, &source.code, &safe)?;
            let filters =
                crate::rls::load(state, user, source.id, source.added_by).await?;
            let filtered = crate::rls::apply(&safe, &filters);
            let result = crate::driver::run_sql(
                &source.backend,
                &filtered,
                u32::try_from(state.config.max_rows).unwrap_or(200),
            )
            .await?;
            let mut payload = crate::driver::to_json(&result);
            payload["sql"] = json!(filtered);
            payload["row_count"] = json!(result.rows.len());
            if let Some(label) = args["label"].as_str() {
                payload["label"] = json!(label);
            }
            if let Some(currency) = args.get("currency_columns") {
                payload["currency_columns"] = currency.clone();
            }
            Ok(payload)
        }
        "get_column_values" => {
            let code = required_str(args, "database_code")?;
            let schema = required_str(args, "schema_name")?;
            let table = required_str(args, "table_name")?;
            let column = required_str(args, "column_name")?;
            if schema == "*" || table == "*" {
                return Err(AppError::BadRequest(
                    "schema_name dan table_name harus spesifik.".into(),
                ));
            }
            if table.to_lowercase().starts_with("view") {
                return Ok(json!({
                    "warning": format!("get_column_values tidak didukung untuk '{table}' karena ini adalah VIEW."),
                    "MANDATORY_AI_ACTION": "Gunakan execute_query dengan SELECT DISTINCT untuk tabel VIEW."
                }));
            }
            if !permissions.allows_table(&code, Some(&schema), &table) {
                return Err(AppError::Forbidden("Access denied.".into()));
            }
            let column_clean: String = column
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if column_clean.is_empty() {
                return Err(AppError::BadRequest("Nama kolom tidak valid.".into()));
            }
            let source = source_for_allowed(state, permissions, &code).await?;
            let kind = source.driver.unwrap_or(Driver::Postgres);
            let full = full_table(kind, &schema, &table);
            let col_ident = quote_ident(kind, &column_clean);
            let sql = format!("SELECT DISTINCT {col_ident} AS nilai FROM {full}");
            let result = crate::driver::run_sql(&source.backend, &sql, 20).await?;
            Ok(json!({
                "database": code,
                "table": format!("{schema}.{table}"),
                "column": column_clean,
                "values": crate::driver::to_json(&result)["rows"].clone(),
            }))
        }
        "get_view_definition" => {
            let code = required_str(args, "database_code")?;
            let schema = required_str(args, "schema_name")?;
            let view = required_str(args, "view_name")?;
            if !permissions.allows_table(&code, Some(&schema), &view) {
                return Err(AppError::Forbidden("Access denied.".into()));
            }
            let source = source_for_allowed(state, permissions, &code).await?;
            let kind = source.driver.unwrap_or(Driver::Postgres);
            let schema_clean: String = schema
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let view_clean: String = view
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let sql = match kind {
                Driver::Postgres => format!(
                    "SELECT pg_get_viewdef('\"{schema_clean}\".\"{view_clean}\"'::regclass, true) AS definition"
                ),
                Driver::MySql => format!(
                    "SELECT VIEW_DEFINITION AS definition FROM information_schema.VIEWS WHERE TABLE_SCHEMA = '{schema_clean}' AND TABLE_NAME = '{view_clean}'"
                ),
                Driver::Sqlite => format!(
                    "SELECT sql AS definition FROM sqlite_master WHERE type = 'view' AND name = '{view_clean}'"
                ),
                Driver::SqlServer => format!(
                    "SELECT OBJECT_DEFINITION(OBJECT_ID('[{schema_clean}].[{view_clean}]')) AS definition"
                ),
                Driver::ClickHouse => format!(
                    "SELECT create_table_query AS definition FROM system.tables WHERE database = '{schema_clean}' AND name = '{view_clean}'"
                ),
            };
            let result = crate::driver::run_sql(&source.backend, &sql, 1).await?;
            Ok(json!({
                "database": code,
                "view": format!("{schema}.{view}"),
                "definition": crate::driver::to_json(&result)["rows"],
            }))
        }
        "get_table_preview" => {
            let code = required_str(args, "database_code")?;
            let schema = required_str(args, "schema_name")?;
            let table = required_str(args, "table_name")?;
            if schema == "*" || table == "*" {
                return Err(AppError::BadRequest(
                    "schema_name dan table_name harus spesifik.".into(),
                ));
            }
            if table.to_lowercase().starts_with("view") {
                return Ok(json!({
                    "warning": format!("'{table}' adalah VIEW — get_table_preview tidak didukung."),
                    "MANDATORY_AI_ACTION": "Gunakan describe_table lalu execute_query dengan WHERE spesifik dan LIMIT 5."
                }));
            }
            if !permissions.allows_table(&code, Some(&schema), &table) {
                return Err(AppError::Forbidden("Access denied.".into()));
            }
            let source = source_for_allowed(state, permissions, &code).await?;
            let kind = source.driver.unwrap_or(Driver::Postgres);
            let full = full_table(kind, &schema, &table);
            let sql = format!("SELECT * FROM {full}");
            let result = crate::driver::run_sql(&source.backend, &sql, 5).await?;
            Ok(json!({
                "database": code,
                "table": format!("{schema}.{table}"),
                "sample_rows": crate::driver::to_json(&result)["rows"],
                "columns": result.columns,
            }))
        }
        other => Err(AppError::BadRequest(format!("Tool tidak dikenal: {other}"))),
    }
}

/// `POST /mcp` — endpoint JSON-RPC 2.0 untuk protokol MCP.
pub async fn handle(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::RawQuery(query): axum::extract::RawQuery,
    Json(body): Json<Value>,
) -> Response {
    let id = body.get("id").cloned();
    let method = body
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let params = body.get("params").cloned().unwrap_or_else(|| json!({}));

    // Notifikasi tidak memerlukan jawaban.
    if id.is_none() && method.starts_with("notifications/") {
        return StatusCode::ACCEPTED.into_response();
    }

    let user = match authenticate(&state, &headers, query.as_deref()).await {
        Ok(user) => user,
        Err(err) => {
            return json_rpc_error(
                id.unwrap_or(Value::Null),
                -32001,
                crate::error::friendly(&err),
            );
        }
    };

    let id = id.unwrap_or(Value::Null);

    match method.as_str() {
        "initialize" => {
            let protocol = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-03-26");
            json_rpc_ok(
                id,
                json!({
                    "protocolVersion": protocol,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "ERP Database MCP Server", "version": "2.0.0" }
                }),
            )
        }
        "ping" => json_rpc_ok(id, json!({})),
        "tools/list" => json_rpc_ok(id, json!({ "tools": tool_list() })),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let permissions = match rbac::load(&state, &user).await {
                Ok(permissions) => permissions,
                Err(err) => return tool_error(id, crate::error::friendly(&err)),
            };
            match call_tool(&state, &user, &permissions, &name, &args).await {
                Ok(value) => tool_text(id, &value),
                Err(err) => tool_error(id, crate::error::friendly(&err)),
            }
        }
        other => json_rpc_error(id, -32601, format!("Method not found: {other}")),
    }
}
