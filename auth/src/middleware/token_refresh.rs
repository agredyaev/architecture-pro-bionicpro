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

/// Промежуточный слой: проверка истечения access_token и автоматическое обновление (SEC-005, PERF-OPT-005).
///
/// Оптимизации:
/// - Читает SessionData из request extensions (заполняется session_guard),
///   минуя повторный Redis GET.
/// - Проверяет `access_token_expires_at` вместо JWT decode; fallback на
///   `is_token_expired()` только при `expires_at == 0` (legacy).
pub async fn token_refresh(
    State(app_state): State<AppState>,
    session: Session,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    // PERF-OPT-005: читаем из extensions, fallback на Redis.
    let mut session_data = if let Some(sd) = req.extensions().get::<SessionData>() {
        sd.clone()
    } else {
        get_session_data(&session).await?
    };

    // PERF-OPT-005: проверяем expires_at, JWT decode только при legacy (expires_at == 0).
    let now = chrono::Utc::now().timestamp();
    let expired = if session_data.access_token_expires_at > 0 {
        session_data.access_token_expires_at <= now
    } else {
        // Legacy fallback: JWT decode.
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

        // Обновляем extensions для downstream.
        req.extensions_mut().insert(session_data);
    }

    Ok(next.run(req).await)
}
