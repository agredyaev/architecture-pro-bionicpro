use axum::{
    extract::Request,
    http::Method,
    middleware::Next,
    response::Response,
};
use tower_sessions::Session;

use crate::error::AppError;
use crate::models::session_data::SessionData;
use crate::services::session::get_session_data;

/// Session validation + CSRF check (SEC-002).
///
/// Stores `SessionData` in request extensions for reuse by downstream
/// middleware and handlers without additional Redis round-trips.
pub async fn session_guard(
    session: Session,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    // SEC-002: CSRF check for mutating methods.
    let needs_csrf = matches!(
        *req.method(),
        Method::POST | Method::PUT | Method::DELETE | Method::PATCH
    );
    if needs_csrf && req.headers().get("x-csrf-token").is_none() {
        return Err(AppError::Forbidden(
            "Missing X-CSRF-Token header".into(),
        ));
    }

    let session_data = get_session_data(&session).await?;
    req.extensions_mut().insert(session_data);
    Ok(next.run(req).await)
}

/// Role guard: requires `prothetic_user` role (SEC-012).
pub async fn require_role_prothetic_user(
    session: Session,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let session_data = if let Some(sd) = req.extensions().get::<SessionData>() {
        sd.clone()
    } else {
        get_session_data(&session).await?
    };

    if !session_data.roles.contains(&"prothetic_user".to_string()) {
        return Err(AppError::Forbidden(
            "Role 'prothetic_user' required".into(),
        ));
    }

    Ok(next.run(req).await)
}
