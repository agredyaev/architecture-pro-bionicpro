use axum::extract::State;
use axum::response::Redirect;
use tower_sessions::Session;

use crate::error::AppError;
use crate::services::session::{get_session_data, invalidate_session};
use crate::services::token::decrypt_refresh_token;
use crate::AppState;

/// POST /logout — инвалидация сессии в Redis, logout в Keycloak, очистка cookie.
pub async fn logout(
    State(app_state): State<std::sync::Arc<AppState>>,
    session: Session,
) -> Result<Redirect, AppError> {
    let session_data = get_session_data(&session).await;

    if let Ok(data) = session_data {
        let refresh_token = decrypt_refresh_token(
            &data.encrypted_refresh_token,
            &app_state.config.encryption_key,
        )
        .ok();

        if let Some(rt) = refresh_token {
            let logout_url = app_state.config.keycloak_logout_url();
            if let Err(e) = app_state
                .http_client
                .post(&logout_url)
                .form(&[
                    ("client_id", app_state.config.keycloak_client_id.as_str()),
                    (
                        "client_secret",
                        app_state.config.keycloak_client_secret.as_str(),
                    ),
                    ("refresh_token", &rt),
                ])
                .send()
                .await
            {
                tracing::warn!(error = %e, "Keycloak logout request failed");
            }
        }

        tracing::info!(user_id = %data.user_id, "User logged out");
    }

    invalidate_session(&session).await?;

    Ok(Redirect::to(&app_state.config.frontend_url))
}
