use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use tower_sessions::Session;

use crate::error::AppError;
use crate::services::session::get_session_data;
use crate::AppState;

/// Промежуточный слой: проверка наличия и валидности сессии.
/// Запросы без активной сессии получают 401.
pub async fn session_guard(
    State(_app_state): State<AppState>,
    session: Session,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let _session_data = get_session_data(&session).await?;
    Ok(next.run(req).await)
}

/// Промежуточный слой: проверка роли prothetic_user для доступа к /reports (SEC-012).
pub async fn require_role_prothetic_user(
    session: Session,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let session_data = get_session_data(&session).await?;

    if !session_data.roles.contains(&"prothetic_user".to_string()) {
        return Err(AppError::Forbidden(
            "Role prothetic_user required".into(),
        ));
    }

    Ok(next.run(req).await)
}
