use axum::{
    extract::{Request, State},
    middleware::Next,
    response::Response,
};
use tower_sessions::Session;

use crate::error::AppError;
use crate::AppState;

/// Промежуточный слой: ротация session_id при запросе к защищённому ресурсу (SEC-006, PERF-OPT-005).
/// Управляется флагом `ROTATE_SESSION_EACH_REQUEST` (по умолчанию `true`).
pub async fn session_rotation(
    State(app_state): State<std::sync::Arc<AppState>>,
    session: Session,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    if app_state.config.rotate_session_each_request {
        session.cycle_id().await.map_err(|e| {
            AppError::Internal(format!("Session rotation: {}", e))
        })?;
    }

    Ok(next.run(req).await)
}
