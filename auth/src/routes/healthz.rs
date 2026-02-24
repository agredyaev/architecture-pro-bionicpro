use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;

use crate::services::health;
use crate::AppState;

/// GET /healthz — проверка работоспособности сервиса и зависимостей.
/// А-005: обработчик не содержит SQL, вызывает сервис.
pub async fn healthz(State(app_state): State<AppState>) -> impl IntoResponse {
    if health::check_db(&app_state.db_pool).await {
        (StatusCode::OK, "ok")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "unhealthy")
    }
}
