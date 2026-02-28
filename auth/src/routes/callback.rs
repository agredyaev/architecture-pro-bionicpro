use axum::extract::{Query, State};
use axum::response::Redirect;
use oauth2::{AuthorizationCode, PkceCodeVerifier, TokenResponse};
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::AppError;
use crate::models::session_data::SessionData;
use crate::services::session::{rotate_session, save_session_data, take_oauth_state};
use crate::services::token::{encrypt_refresh_token, extract_claims};
use crate::AppState;

#[derive(Debug, Deserialize)]
pub struct CallbackParams {
    pub code: String,
    pub state: String,
}

/// GET /callback — обмен кода авторизации на маркеры через PKCE (SEC-001).
/// Шифрование refresh_token (SEC-004), сохранение в Redis (SEC-003).
/// Установка cookie HttpOnly, Secure, SameSite=Strict (SEC-002).
pub async fn callback(
    State(app_state): State<std::sync::Arc<AppState>>,
    session: Session,
    Query(params): Query<CallbackParams>,
) -> Result<Redirect, AppError> {
    let oauth_state = take_oauth_state(&session).await?;

    if params.state != oauth_state.csrf_state {
        return Err(AppError::BadRequest("CSRF state mismatch".into()));
    }

    let http_client = oauth2::reqwest::async_http_client;
    let token_response = app_state
        .oauth_client
        .exchange_code(AuthorizationCode::new(params.code))
        .set_pkce_verifier(PkceCodeVerifier::new(oauth_state.pkce_verifier))
        .request_async(http_client)
        .await
        .map_err(|e| AppError::KeycloakError(format!("Token exchange: {}", e)))?;

    let access_token = token_response.access_token().secret().clone();
    let refresh_token = token_response
        .refresh_token()
        .map(|rt| rt.secret().clone())
        .ok_or_else(|| AppError::KeycloakError("No refresh_token in response".into()))?;

    let claims = extract_claims(&access_token)?;
    let roles = claims
        .realm_access
        .map(|ra| ra.roles)
        .unwrap_or_default();

    let encrypted_rt =
        encrypt_refresh_token(&refresh_token, &app_state.config.encryption_key)?;

    let expires_at = claims.exp.unwrap_or(0);

    let session_data = SessionData {
        access_token,
        encrypted_refresh_token: encrypted_rt,
        user_id: claims.sub,
        username: claims.preferred_username.unwrap_or_default(),
        email: claims.email,
        roles,
        access_token_expires_at: expires_at,
    };

    save_session_data(&session, &session_data).await?;

    // SEC-006: ротация session_id при аутентификации.
    rotate_session(&session).await?;

    tracing::info!(
        user_id = %session_data.user_id,
        username = %session_data.username,
        "Authentication successful"
    );

    Ok(Redirect::to(&app_state.config.frontend_url))
}
