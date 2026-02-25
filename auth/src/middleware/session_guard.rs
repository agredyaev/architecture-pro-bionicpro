use axum::{
    extract::Request,
    middleware::Next,
    response::Response,
};
use tower_sessions::Session;

use crate::error::AppError;
use crate::models::session_data::SessionData;
use crate::services::session::get_session_data;

/// Промежуточный слой: проверка наличия активной сессии (SEC-002, PERF-OPT-005).
/// Сохраняет SessionData в request extensions для повторного использования
/// в token_refresh и обработчиках без дополнительных Redis-запросов.
pub async fn session_guard(
    session: Session,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let session_data = get_session_data(&session).await?;
    // PERF-OPT-005: сохранить в extensions для downstream middleware/handlers.
    req.extensions_mut().insert(session_data);
    Ok(next.run(req).await)
}

/// Промежуточный слой: проверка роли `prothetic_user` (SEC-012).
pub async fn require_role_prothetic_user(
    session: Session,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    // PERF-OPT-005: пробуем из extensions (уже заполнено session_guard).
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
