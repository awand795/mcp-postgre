use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Unauthorized(String),
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("terjadi masalah pada server")]
    Internal(String),
    #[error("kesalahan database")]
    Db(#[from] sqlx::Error),
}

impl AppError {
    pub fn internal(err: impl std::fmt::Display) -> Self {
        AppError::Internal(err.to_string())
    }

    fn status(&self) -> StatusCode {
        match self {
            AppError::BadRequest(_) => StatusCode::BAD_REQUEST,
            AppError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            AppError::Forbidden(_) => StatusCode::FORBIDDEN,
            AppError::NotFound(_) => StatusCode::NOT_FOUND,
            AppError::Conflict(_) => StatusCode::CONFLICT,
            AppError::Internal(_) | AppError::Db(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

/// Pesan yang aman ditampilkan ke pengguna.
///
/// Kesalahan basis data tidak dibuka apa adanya, karena isinya memuat nama tabel,
/// kueri, atau petunjuk koneksi yang tidak perlu dilihat pengguna.
pub fn friendly(err: &AppError) -> String {
    match err {
        AppError::Internal(raw) => {
            tracing::error!(error = %raw, "internal error");
            "Terjadi masalah pada server.".to_string()
        }
        AppError::Db(raw) => {
            tracing::error!(error = %raw, "database error");
            "Terjadi masalah saat mengakses database.".to_string()
        }
        other => other.to_string(),
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status();
        let message = friendly(&self);

        (status, Json(json!({ "error": message }))).into_response()
    }
}
