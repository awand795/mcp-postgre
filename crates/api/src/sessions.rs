use serde::{Deserialize, Serialize};

use crate::{auth::CurrentUser, error::AppError, state::AppState};

/// Baris pesan: id, peran, isi, bukti tool (JSON), waktu dibuat.
type MessageRow = (
    i64,
    String,
    Option<String>,
    Option<String>,
    chrono::NaiveDateTime,
);

#[derive(Debug, Serialize)]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    pub is_pinned: bool,
    pub updated_at: chrono::NaiveDateTime,
}

#[derive(Debug, Serialize)]
pub struct MessageItem {
    pub id: i64,
    pub role: String,
    pub content: Option<String>,
    /// Bukti tool tersimpan sebagai teks JSON; null bila pesan tidak memanggil tool.
    pub tool_results: Option<String>,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Debug, Serialize)]
pub struct SessionDetail {
    pub session: SessionHeader,
    pub history: Vec<MessageItem>,
}

#[derive(Debug, Serialize)]
pub struct SessionHeader {
    pub id: String,
    pub title: String,
    pub is_pinned: bool,
}

#[derive(Debug, Deserialize)]
pub struct SessionQuery {
    pub q: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub async fn list_sessions(
    axum::extract::State(state): axum::extract::State<AppState>,
    user: CurrentUser,
    axum::extract::Query(query): axum::extract::Query<SessionQuery>,
) -> Result<axum::Json<Vec<SessionSummary>>, AppError> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let search = query.q.map(|q| format!("%{}%", q.trim()));

    let rows: Vec<(i64, String, bool, chrono::NaiveDateTime)> = sqlx::query_as(
        "SELECT id, title, is_pinned, updated_at
         FROM chat_sessions
         WHERE user_id = $1 AND ($2::text IS NULL OR title ILIKE $2)
         ORDER BY is_pinned DESC, updated_at DESC
         LIMIT $3 OFFSET $4",
    )
    .bind(user.id)
    .bind(search)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.db)
    .await?;

    Ok(axum::Json(
        rows.into_iter()
            .map(|(id, title, is_pinned, updated_at)| SessionSummary {
                id: id.to_string(),
                title,
                is_pinned,
                updated_at,
            })
            .collect(),
    ))
}

async fn ensure_owner(
    state: &AppState,
    user: &CurrentUser,
    id: i64,
) -> Result<(String, bool), AppError> {
    let row: Option<(String, bool)> =
        sqlx::query_as("SELECT title, is_pinned FROM chat_sessions WHERE id = $1 AND user_id = $2")
            .bind(id)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;

    row.ok_or_else(|| AppError::NotFound("Sesi tidak ditemukan.".into()))
}

pub async fn get_session(
    axum::extract::State(state): axum::extract::State<AppState>,
    user: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<SessionDetail>, AppError> {
    let (title, is_pinned) = ensure_owner(&state, &user, id).await?;

    let rows: Vec<MessageRow> = sqlx::query_as(
        "SELECT id, role, content, tool_results, created_at FROM chat_messages
         WHERE chat_session_id = $1 ORDER BY created_at ASC, id ASC",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;

    Ok(axum::Json(SessionDetail {
        session: SessionHeader {
            id: id.to_string(),
            title,
            is_pinned,
        },
        history: rows
            .into_iter()
            .map(
                |(id, role, content, tool_results, created_at)| MessageItem {
                    id,
                    role,
                    content,
                    tool_results,
                    created_at,
                },
            )
            .collect(),
    }))
}

pub async fn delete_session(
    axum::extract::State(state): axum::extract::State<AppState>,
    user: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    ensure_owner(&state, &user, id).await?;
    sqlx::query("DELETE FROM chat_sessions WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user.id)
        .execute(&state.db)
        .await?;

    Ok(axum::Json(serde_json::json!({ "success": true })))
}

#[derive(Debug, Deserialize)]
pub struct RenamePayload {
    pub title: String,
}

pub async fn rename_session(
    axum::extract::State(state): axum::extract::State<AppState>,
    user: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
    axum::Json(payload): axum::Json<RenamePayload>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    let title = payload.title.trim();
    if title.is_empty() || title.chars().count() > 255 {
        return Err(AppError::BadRequest(
            "Judul sesi wajib diisi, maksimal 255 karakter.".into(),
        ));
    }

    ensure_owner(&state, &user, id).await?;
    sqlx::query("UPDATE chat_sessions SET title = $1, updated_at = now() WHERE id = $2")
        .bind(title)
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(axum::Json(serde_json::json!({ "success": true })))
}

pub async fn toggle_pin(
    axum::extract::State(state): axum::extract::State<AppState>,
    user: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    ensure_owner(&state, &user, id).await?;

    // updated_at sengaja tidak diubah agar sesi yang di-unpin kembali ke posisi semula.
    let (is_pinned,): (bool,) = sqlx::query_as(
        "UPDATE chat_sessions SET is_pinned = NOT is_pinned WHERE id = $1 RETURNING is_pinned",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await?;

    Ok(axum::Json(
        serde_json::json!({ "success": true, "is_pinned": is_pinned }),
    ))
}
