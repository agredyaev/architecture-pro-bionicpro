use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::IntoResponse,
};
use reqwest::header::{AUTHORIZATION, CONNECTION, TRANSFER_ENCODING};
use tower_sessions::Session;

use crate::error::AppError;
use crate::services::session::get_session_data;
use crate::AppState;

/// Прокси к внешнему API (PERF-OPT-004: streaming request/response body).
///
/// Вместо буферизации тела в памяти через `to_bytes()`, входящее и исходящее тела
/// передаются потоково. Это снижает пиковое потребление RSS с 2×2MB до ~0.
pub async fn proxy_to_api(
    State(app_state): State<std::sync::Arc<AppState>>,
    session: Session,
    req: Request,
) -> Result<impl IntoResponse, AppError> {
    let session_data = get_session_data(&session).await?;

    let path = req.uri().path().to_string();
    let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let method = req.method().clone();

    let target_url = format!("http://api:8000{}{}", path, query);

    // PERF-OPT-004: стрим входящего тела без буферизации.
    let (parts, body) = req.into_parts();
    let stream_body = reqwest::Body::wrap_stream(body.into_data_stream());

    let mut request_builder = app_state
        .http_client
        .request(
            reqwest::Method::from_bytes(method.as_str().as_bytes()).unwrap_or(reqwest::Method::GET),
            &target_url,
        )
        .header(
            AUTHORIZATION,
            format!("Bearer {}", session_data.access_token),
        )
        .body(stream_body);

    // Прокидываем оригинальные заголовки, кроме hop-by-hop.
    for (key, value) in parts.headers.iter() {
        if key != TRANSFER_ENCODING && key != CONNECTION && key != AUTHORIZATION {
            request_builder = request_builder.header(key.clone(), value.clone());
        }
    }

    let response = request_builder
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Proxy request: {}", e)))?;

    let status = StatusCode::from_u16(response.status().as_u16())
        .unwrap_or(StatusCode::BAD_GATEWAY);

    let mut headers = HeaderMap::new();
    for (key, value) in response.headers().iter() {
        if key != TRANSFER_ENCODING && key != CONNECTION {
            if let Ok(v) = HeaderValue::from_bytes(value.as_bytes()) {
                headers.insert(key.clone(), v);
            }
        }
    }

    // PERF-OPT-004: стрим исходящего тела без response.bytes().
    let body_stream = response.bytes_stream();
    let body = Body::from_stream(body_stream);

    Ok((status, headers, body))
}
