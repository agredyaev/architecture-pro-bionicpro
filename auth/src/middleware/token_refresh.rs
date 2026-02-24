use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use oauth2::{RefreshToken, TokenResponse};
use tower_sessions::Session;

use crate::error::AppError;
use crate::services::session::{get_session_data, update_session_data};
use crate::services::token::{
    decrypt_refresh_token, encrypt_refresh_token, extract_claims, is_token_expired,
};
use crate::AppState;

/// Промежуточный слой: автообновление access_token через refresh_token
/// при истечении срока (SEC-005).
/// Ротация session_id выполняется в session_rotation middleware (SEC-006, DRY).
pub async fn token_refresh(
    State(app_state): State<AppState>,
    session: Session,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let mut session_data = get_session_data(&session).await?;

    if is_token_expired(&session_data.access_token) {
        tracing::info!(
            user_id = %session_data.user_id,
            "access_token expired, refreshing via refresh_token"
        );

        let refresh_token = decrypt_refresh_token(
            &session_data.encrypted_refresh_token,
            &app_state.config.encryption_key,
        )?;

        let http_client = oauth2::reqwest::async_http_client;
        let token_response = app_state
            .oauth_client
            .exchange_refresh_token(&RefreshToken::new(refresh_token))
            .request_async(http_client)
            .await
            .map_err(|e| {
                AppError::TokenRefreshFailed(format!("Refresh token exchange: {}", e))
            })?;

        let new_access_token = token_response.access_token().secret().clone();
        let new_refresh_token = token_response
            .refresh_token()
            .map(|rt| rt.secret().clone());

        let claims = extract_claims(&new_access_token)?;

        session_data.access_token = new_access_token;
        session_data.access_token_expires_at = claims.exp.unwrap_or(0);

        if let Some(new_rt) = new_refresh_token {
            session_data.encrypted_refresh_token =
                encrypt_refresh_token(&new_rt, &app_state.config.encryption_key)?;
        }

        session_data.roles = claims
            .realm_access
            .map(|ra| ra.roles)
            .unwrap_or_default();

        update_session_data(&session, &session_data).await?;

        tracing::info!(
            user_id = %session_data.user_id,
            "access_token refreshed successfully"
        );
    }

    Ok(next.run(req).await)
}
