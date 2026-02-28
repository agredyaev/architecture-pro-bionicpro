use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::Response;

use crate::services::health;
use crate::AppState;

// Fixed-size bodies with known Content-Length — avoids dynamic BytesMut growth.
static BODY_OK: &[u8] = b"ok";
static BODY_UNHEALTHY: &[u8] = b"unhealthy";

/// GET /healthz — liveness and dependency check (А-005).
pub async fn healthz(State(app_state): State<std::sync::Arc<AppState>>) -> Response {
    if health::check_db_cached(&app_state.health_cache, &app_state.db_pool).await {
        Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_LENGTH, BODY_OK.len())
            .header(header::CONTENT_TYPE, "text/plain")
            .body(axum::body::Body::from(BODY_OK))
            .unwrap()
    } else {
        Response::builder()
            .status(StatusCode::SERVICE_UNAVAILABLE)
            .header(header::CONTENT_LENGTH, BODY_UNHEALTHY.len())
            .header(header::CONTENT_TYPE, "text/plain")
            .body(axum::body::Body::from(BODY_UNHEALTHY))
            .unwrap()
    }
}
