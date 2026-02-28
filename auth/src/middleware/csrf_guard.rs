use axum::extract::Request;
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;

use crate::error::AppError;

/// Промежуточный слой: проверка CSRF-токена для запросов, изменяющих состояние.
/// Запросы POST, PUT, DELETE обязаны содержать заголовок `X-CSRF-Token`.
/// GET, HEAD, OPTIONS пропускаются без проверки.
pub async fn csrf_guard(
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let dominated_by_csrf = matches!(
        *req.method(),
        Method::POST | Method::PUT | Method::DELETE | Method::PATCH
    );

    if dominated_by_csrf {
        let has_token = req.headers().get("x-csrf-token").is_some();
        if !has_token {
            return Err(AppError::Forbidden(
                "Missing X-CSRF-Token header".into(),
            ));
        }
    }

    Ok(next.run(req).await)
}
