use axum::{
    extract::{Request, State},
    middleware::Next,
    response::Response,
};
use tower_sessions::Session;

use crate::error::AppError;
use crate::models::session_data::SessionData;
use crate::services::session::{get_session_data, update_session_data};
use crate::services::token::{exchange_refresh_token, is_token_expired};
use crate::AppState;

/// Access token refresh + session rotation (SEC-005, SEC-006, AUTH-002).
///
/// Reads `SessionData` from request extensions (set by `session_guard`) to
/// avoid a second Redis round-trip.
pub async fn token_refresh(
    State(app_state): State<std::sync::Arc<AppState>>,
    session: Session,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let mut session_data = if let Some(sd) = req.extensions().get::<SessionData>() {
        sd.clone()
    } else {
        get_session_data(&session).await?
    };

    let now = chrono::Utc::now().timestamp();
    let expired = if session_data.access_token_expires_at > 0 {
        session_data.access_token_expires_at <= now
    } else {
        // Legacy: no expires_at stored — fall back to JWT decode.
        is_token_expired(&session_data.access_token)
    };

    if expired {
        tracing::info!(
            user_id = %session_data.user_id,
            "access_token expired, refreshing via refresh_token"
        );

        let new_tokens = exchange_refresh_token(
            &app_state.oauth_client,
            &app_state.http_client,
            &session_data.encrypted_refresh_token,
            &app_state.config.encryption_key,
        )
        .await?;

        session_data.access_token = new_tokens.access_token;
        session_data.encrypted_refresh_token = new_tokens.encrypted_refresh_token;
        session_data.access_token_expires_at = new_tokens.expires_at;

        update_session_data(&session, &session_data).await?;

        req.extensions_mut().insert(session_data);
    }

    // AUTH-002: optional session ID rotation per request (SEC-006), controlled
    // by ROTATE_SESSION_EACH_REQUEST env var (default false — AUTH-003).
    if app_state.config.rotate_session_each_request {
        session.cycle_id().await.map_err(|e| {
            AppError::Internal(format!("session rotation: {e}"))
        })?;
    }

    Ok(next.run(req).await)
}
