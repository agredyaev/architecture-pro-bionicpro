use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::{header, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};

/// Pre-built CORS header values — allocated once at startup, shared via `Arc<AppState>`.
#[derive(Debug, Clone)]
pub struct CorsConfig {
    pub allow_origin: header::HeaderValue,
    pub allow_methods: header::HeaderValue,
    pub allow_headers: header::HeaderValue,
    pub max_age: header::HeaderValue,
    pub allow_credentials: header::HeaderValue,
    pub vary: header::HeaderValue,
}

impl CorsConfig {
    /// Build from the validated `FRONTEND_URL` string (AUTH-004).
    #[must_use]
    pub fn new(frontend_url: &str) -> Self {
        Self {
            allow_origin: header::HeaderValue::from_str(frontend_url)
                .expect("FRONTEND_URL must be a valid header value"),
            allow_methods: header::HeaderValue::from_static("GET, POST, OPTIONS"),
            allow_headers: header::HeaderValue::from_static(
                "content-type, x-csrf-token",
            ),
            max_age: header::HeaderValue::from_static("86400"),
            allow_credentials: header::HeaderValue::from_static("true"),
            vary: header::HeaderValue::from_static("Origin"),
        }
    }
}

/// Axum middleware: CORS enforcement.
pub async fn cors_middleware(
    State(state): State<Arc<crate::AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let cors = &state.cors_config;

    // OPTIONS preflight — respond immediately, no downstream call needed.
    if req.method() == Method::OPTIONS {
        return (
            StatusCode::NO_CONTENT,
            [
                (header::ACCESS_CONTROL_ALLOW_ORIGIN, cors.allow_origin.clone()),
                (
                    header::ACCESS_CONTROL_ALLOW_METHODS,
                    cors.allow_methods.clone(),
                ),
                (
                    header::ACCESS_CONTROL_ALLOW_HEADERS,
                    cors.allow_headers.clone(),
                ),
                (
                    header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
                    cors.allow_credentials.clone(),
                ),
                (header::ACCESS_CONTROL_MAX_AGE, cors.max_age.clone()),
                (header::VARY, cors.vary.clone()),
            ],
        )
            .into_response();
    }

    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        cors.allow_origin.clone(),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
        cors.allow_credentials.clone(),
    );
    headers.insert(header::VARY, cors.vary.clone());
    response
}
