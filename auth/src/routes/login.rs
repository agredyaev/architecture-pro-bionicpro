use axum::extract::State;
use axum::response::Redirect;
use oauth2::{CsrfToken, PkceCodeChallenge, Scope};
use tower_sessions::Session;

use crate::error::AppError;
use crate::models::session_data::OAuthState;
use crate::services::session::save_oauth_state;
use crate::AppState;

/// GET /login — генерация PKCE challenge, сохранение state в сессию,
/// редирект на Keycloak (SEC-001).
pub async fn login(
    State(state): State<std::sync::Arc<AppState>>,
    session: Session,
) -> Result<Redirect, AppError> {
    let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();
    let nonce = uuid::Uuid::new_v4().to_string();

    let (auth_url, csrf_state) = state
        .oauth_client
        .authorize_url(CsrfToken::new_random)
        .add_scope(Scope::new("openid".into()))
        .add_scope(Scope::new("profile".into()))
        .add_scope(Scope::new("email".into()))
        .set_pkce_challenge(pkce_challenge)
        .add_extra_param("nonce", &nonce)
        .url();

    let oauth_state = OAuthState {
        csrf_state: csrf_state.secret().clone(),
        pkce_verifier: pkce_verifier.secret().clone(),
        nonce,
    };

    save_oauth_state(&session, &oauth_state).await?;

    tracing::info!("Redirecting to Keycloak for authentication");
    Ok(Redirect::to(auth_url.as_str()))
}
