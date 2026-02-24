use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;
use tower_sessions::Session;

use crate::error::AppError;
use crate::services::session::rotate_session;

/// Промежуточный слой: ротация session_id при каждом запросе
/// к защищённому ресурсу (SEC-006).
/// Перепривязка маркеров к новому session_id, обновление cookie.
/// Правило действует независимо от выполнения refresh.
pub async fn session_rotation(
    session: Session,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let response = next.run(req).await;

    if response.status().is_success() {
        rotate_session(&session).await?;
        tracing::debug!("Session ID rotated");
    }

    Ok(response)
}
