use tower_sessions::Session;

use crate::error::AppError;
use crate::models::session_data::{OAuthState, SessionData};

const SESSION_DATA_KEY: &str = "session_data";
const OAUTH_STATE_KEY: &str = "oauth_state";

/// Сохранение данных сессии (маркеры, профиль) в Redis.
pub async fn save_session_data(
    session: &Session,
    data: &SessionData,
) -> Result<(), AppError> {
    session
        .insert(SESSION_DATA_KEY, data.clone())
        .await
        .map_err(|e| AppError::Internal(format!("Session save: {}", e)))?;
    Ok(())
}

/// Чтение данных сессии из Redis.
pub async fn get_session_data(session: &Session) -> Result<SessionData, AppError> {
    session
        .get::<SessionData>(SESSION_DATA_KEY)
        .await
        .map_err(|e| AppError::Internal(format!("Session read: {}", e)))?
        .ok_or(AppError::SessionNotFound)
}

/// Обновление данных сессии (при обновлении маркеров).
pub async fn update_session_data(
    session: &Session,
    data: &SessionData,
) -> Result<(), AppError> {
    session
        .insert(SESSION_DATA_KEY, data.clone())
        .await
        .map_err(|e| AppError::Internal(format!("Session update: {}", e)))?;
    Ok(())
}

/// Сохранение OAuth state (PKCE verifier + CSRF state) перед редиректом в Keycloak.
pub async fn save_oauth_state(
    session: &Session,
    state: &OAuthState,
) -> Result<(), AppError> {
    session
        .insert(OAUTH_STATE_KEY, state.clone())
        .await
        .map_err(|e| AppError::Internal(format!("OAuth state save: {}", e)))?;
    Ok(())
}

/// Чтение и удаление OAuth state после получения кода авторизации.
pub async fn take_oauth_state(session: &Session) -> Result<OAuthState, AppError> {
    let state = session
        .get::<OAuthState>(OAUTH_STATE_KEY)
        .await
        .map_err(|e| AppError::Internal(format!("OAuth state read: {}", e)))?
        .ok_or(AppError::BadRequest("OAuth state not found in session".into()))?;
    session
        .remove::<OAuthState>(OAUTH_STATE_KEY)
        .await
        .map_err(|e| AppError::Internal(format!("OAuth state remove: {}", e)))?;
    Ok(state)
}

/// Ротация session_id: создание нового идентификатора сессии
/// с сохранением данных (SEC-006).
pub async fn rotate_session(session: &Session) -> Result<(), AppError> {
    session.cycle_id().await.map_err(|e| {
        AppError::Internal(format!("Session rotation: {}", e))
    })?;
    Ok(())
}

/// Инвалидация сессии (выход).
pub async fn invalidate_session(session: &Session) -> Result<(), AppError> {
    session.flush().await.map_err(|e| {
        AppError::Internal(format!("Session flush: {}", e))
    })?;
    Ok(())
}
