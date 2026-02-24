use axum::Json;
use serde::Serialize;
use tower_sessions::Session;

use crate::error::AppError;
use crate::services::session::get_session_data;

#[derive(Debug, Serialize)]
pub struct UserInfo {
    pub user_id: String,
    pub username: String,
    pub email: Option<String>,
    pub roles: Vec<String>,
}

/// GET /me — информация о текущем пользователе из сессии.
pub async fn me(session: Session) -> Result<Json<UserInfo>, AppError> {
    let data = get_session_data(&session).await?;

    Ok(Json(UserInfo {
        user_id: data.user_id,
        username: data.username,
        email: data.email,
        roles: data.roles,
    }))
}
