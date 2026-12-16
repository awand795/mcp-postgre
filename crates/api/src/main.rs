mod admin;
mod ai;
mod auth;
mod chat;
mod config;
mod crypt;
mod datasource;
mod driver;
mod error;
mod export;
mod rbac;
mod sessions;
mod sqlserver;
mod state;
mod tools;

use axum::{
    http::{header, HeaderValue, Method, StatusCode},
    routing::{delete, get, post, put},
    Json, Router,
};
use serde_json::json;
use tower_http::{
    compression::CompressionLayer,
    cors::{AllowOrigin, CorsLayer},
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

use crate::state::AppState;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    // Subperintah utilitas: cetak hash bcrypt tanpa menjalankan server.
    let mut args = std::env::args().skip(1);
    if let Some(command) = args.next() {
        if command == "hash-password" {
            let plain = args.next().ok_or_else(|| {
                anyhow::anyhow!("Pemakaian: darkoai-api hash-password '<password>'")
            })?;
            println!("{}", auth::hash_for_seed(&plain));
            return Ok(());
        }

        anyhow::bail!("Perintah tidak dikenal: {command}");
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "darkoai_api=info,tower_http=info".into()),
        )
        .init();

    let config = config::Config::from_env()?;
    let bind_addr = config.bind_addr.clone();
    let static_dir = config.static_dir.clone();
    let cors_origin = config.cors_origin.clone();

    let state = AppState::new(config).await?;
    state.health().await?;

    let api = Router::new()
        .route("/health", get(health))
        .route("/auth/login", post(auth::login))
        .route("/auth/me", get(auth::me))
        .route("/chat/send", post(chat::send))
        .route("/sessions", get(sessions::list_sessions))
        .route("/sessions/{id}", get(sessions::get_session))
        .route("/sessions/{id}", delete(sessions::delete_session))
        .route("/sessions/{id}", put(sessions::rename_session))
        .route("/sessions/{id}/pin", post(sessions::toggle_pin))
        .route("/admin/stats", get(admin::stats))
        .route("/admin/users", get(admin::list_users))
        .route("/admin/users", post(admin::create_user))
        .route("/admin/users/{id}", put(admin::update_user))
        .route("/admin/users/{id}", delete(admin::delete_user))
        .route(
            "/admin/users/{id}/ai-config",
            post(admin::update_user_ai_config),
        )
        .route(
            "/admin/users/{id}/ai-models/{model_id}/toggle",
            post(admin::toggle_user_model),
        )
        .route(
            "/admin/users/{id}/ai-keys/{key_id}/toggle",
            post(admin::toggle_user_key),
        )
        .route(
            "/admin/users/{id}/mcp-token",
            post(admin::regenerate_mcp_token),
        )
        .route(
            "/admin/users/{id}/mcp-token",
            delete(admin::revoke_mcp_token),
        )
        .route("/admin/roles", get(admin::list_roles))
        .route("/admin/roles", post(admin::create_role))
        .route("/admin/roles/{id}", put(admin::update_role))
        .route("/admin/roles/{id}", delete(admin::delete_role))
        .route(
            "/admin/roles/{id}/permissions",
            get(admin::list_role_permissions),
        )
        .route(
            "/admin/roles/{id}/permissions",
            post(admin::update_role_permissions),
        )
        .route("/admin/tables", get(admin::list_available_tables))
        .route("/admin/databases", get(admin::list_databases))
        .route("/admin/databases/{id}/test", post(admin::test_connection))
        .route("/admin/models", get(admin::list_models))
        .route("/chat/export/excel", post(export::export_excel))
        .route("/chat/export/pdf", post(export::export_pdf))
        .route(
            "/admin/ai/providers",
            get(ai::list_providers).post(ai::create_provider),
        )
        .route("/admin/ai/providers/{id}", delete(ai::delete_provider))
        .route(
            "/admin/ai/providers/{id}/toggle",
            post(ai::toggle_provider),
        )
        .route("/admin/ai/models", post(ai::create_model))
        .route("/admin/ai/models/{id}", delete(ai::delete_model))
        .route("/admin/ai/models/{id}/toggle", post(ai::toggle_model))
        .route("/admin/ai/keys", post(ai::create_key))
        .route("/admin/ai/keys/{id}", put(ai::update_key).delete(ai::delete_key))
        .route("/admin/ai/keys/{id}/reset-limit", post(ai::reset_key_limit))
        .route("/admin/ai/keys/{id}/health-check", post(ai::health_check))
        .route("/admin/ai/keys/status", get(ai::poll_key_status))
        .layer(TraceLayer::new_for_http())
        .layer(CompressionLayer::new())
        .with_state(state);

    let origins: Vec<HeaderValue> = cors_origin
        .split(',')
        .filter_map(|origin| origin.trim().parse::<HeaderValue>().ok())
        .collect();

    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(if origins.is_empty() {
            vec![HeaderValue::from_static("http://localhost:5173")]
        } else {
            origins
        }))
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION]);

    let index = format!("{static_dir}/index.html");
    let spa = ServeDir::new(&static_dir).fallback(ServeFile::new(&index));

    let app = Router::new()
        .nest("/api", api)
        .fallback_service(spa)
        .layer(cors);

    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    tracing::info!("DarkoAI API listening on http://{bind_addr}");

    axum::serve(listener, app).await?;
    Ok(())
}

async fn health(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    match state.health().await {
        Ok(()) => Ok(Json(json!({ "status": "ok" }))),
        Err(err) => {
            tracing::error!(error = %err, "health check failed");
            Err((
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "status": "degraded", "error": "database tidak terjangkau" })),
            ))
        }
    }
}
