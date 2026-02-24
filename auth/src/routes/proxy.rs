use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use tower_sessions::Session;

use crate::error::AppError;
use crate::services::session::get_session_data;
use crate::AppState;

/// Проксирование запросов к API с access_token из сессии.
/// Промежуточный слой session_guard + token_refresh
/// отрабатывает до вызова этого обработчика.
pub async fn proxy_to_api(
    State(app_state): State<AppState>,
    session: Session,
    req: Request<Body>,
) -> Result<Response, AppError> {
    let session_data = get_session_data(&session).await?;

    let path = req.uri().path();
    let query = req
        .uri()
        .query()
        .map(|q| format!("?{}", q))
        .unwrap_or_default();
    let method = req.method().clone();
    let content_type = req.headers().get(header::CONTENT_TYPE).cloned();

    let target_url = format!("http://api:8000{}{}", path, query);

    let body_bytes = axum::body::to_bytes(req.into_body(), 2 * 1024 * 1024)
        .await
        .map_err(|e| AppError::BadRequest(format!("Body read: {}", e)))?;

    let mut proxy_req = app_state
        .http_client
        .request(method, &target_url)
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", session_data.access_token),
        )
        .body(body_bytes);

    if let Some(ct) = content_type {
        proxy_req = proxy_req.header(header::CONTENT_TYPE, ct);
    }

    let response = proxy_req
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Proxy request: {}", e)))?;

    let status = response.status();
    let headers = response.headers().clone();
    let body = response
        .bytes()
        .await
        .map_err(|e| AppError::Internal(format!("Proxy body: {}", e)))?;

    let mut builder = Response::builder().status(status);
    for (key, value) in headers.iter() {
        if key != header::TRANSFER_ENCODING && key != header::CONNECTION {
            builder = builder.header(key, value);
        }
    }

    builder
        .body(Body::from(body))
        .map_err(|e| AppError::Internal(format!("Response build: {}", e)))
}
