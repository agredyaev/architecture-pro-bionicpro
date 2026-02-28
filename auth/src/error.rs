use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Unauthorized: {0}")]
    Unauthorized(String),

    #[error("Forbidden: {0}")]
    Forbidden(String),

    #[error("Bad request: {0}")]
    BadRequest(String),

    #[error("Session not found")]
    SessionNotFound,

    #[error("Token expired")]
    #[allow(dead_code)]
    TokenExpired,

    #[error("Token refresh failed: {0}")]
    TokenRefreshFailed(String),

    #[error("Encryption error: {0}")]
    EncryptionError(String),

    #[error("Keycloak error: {0}")]
    KeycloakError(String),

    #[error("Database error: {0}")]
    DatabaseError(#[from] sqlx::Error),

    #[error("HTTP client error: {0}")]
    HttpClientError(#[from] reqwest::Error),

    #[error("Data not ready: {0}")]
    DataNotReady(String),

    #[error("S3 error: {0}")]
    S3Error(String),

    #[error("Internal error: {0}")]
    Internal(String),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message) = match &self {
            AppError::Unauthorized(msg) => (StatusCode::UNAUTHORIZED, msg.clone()),
            AppError::Forbidden(msg) => (StatusCode::FORBIDDEN, msg.clone()),
            AppError::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg.clone()),
            AppError::SessionNotFound => {
                (StatusCode::UNAUTHORIZED, "Session not found".into())
            }
            AppError::TokenExpired => {
                (StatusCode::UNAUTHORIZED, "Token expired".into())
            }
            AppError::TokenRefreshFailed(msg) => {
                (StatusCode::UNAUTHORIZED, msg.clone())
            }
            AppError::EncryptionError(msg) => {
                (StatusCode::INTERNAL_SERVER_ERROR, msg.clone())
            }
            AppError::KeycloakError(msg) => {
                (StatusCode::BAD_GATEWAY, msg.clone())
            }
            AppError::DatabaseError(_) => {
                (StatusCode::INTERNAL_SERVER_ERROR, "Database error".into())
            }
            AppError::HttpClientError(_) => {
                (StatusCode::BAD_GATEWAY, "External service error".into())
            }
            AppError::DataNotReady(msg) => {
                (StatusCode::UNPROCESSABLE_ENTITY, msg.clone())
            }
            AppError::S3Error(msg) => {
                (StatusCode::BAD_GATEWAY, msg.clone())
            }
            AppError::Internal(msg) => {
                (StatusCode::INTERNAL_SERVER_ERROR, msg.clone())
            }
        };

        tracing::error!(status = %status, error = %self);

        // Pre-serialize and set Content-Length to avoid dynamic BytesMut growth.
        let body_bytes = serde_json::to_vec(&json!({ "error": message }))
            .unwrap_or_default();

        axum::http::Response::builder()
            .status(status)
            .header(axum::http::header::CONTENT_TYPE, "application/json")
            .header(axum::http::header::CONTENT_LENGTH, body_bytes.len())
            .body(axum::body::Body::from(body_bytes))
            .unwrap()
    }
}
