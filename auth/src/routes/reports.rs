use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::AppError;
use crate::services::reports;
use crate::services::reports::validate_date;
use crate::services::session::get_session_data;
use crate::AppState;

#[derive(Debug, Deserialize)]
pub struct ReportQuery {
    pub date_from: Option<String>,
    pub date_to: Option<String>,
}

/// GET /api/reports (RPT-002, RPT-003, RPT-004, PERF-001, PERF-003, PERF-OPT-003).
///
/// Поток обработки:
/// 1. Извлечение user_id из сессии (RPT-003).
/// 2. Формирование ключа → HEAD в Minio → presigned URL (HIT) или:
/// 3. Проверка доступности данных (RPT-004, с Redis-кешем max_date).
/// 4. ClickHouse → PUT в Minio → presigned URL (MISS).
/// 5. Возврат CDN URL клиенту. Прямые ссылки на minio:9000 запрещены.
pub async fn get_reports(
    State(app_state): State<std::sync::Arc<AppState>>,
    session: Session,
    Query(params): Query<ReportQuery>,
) -> Result<impl IntoResponse, AppError> {
    let session_data = get_session_data(&session).await?;

    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let date_from = params.date_from.unwrap_or_else(|| today.clone());
    let date_to = params.date_to.unwrap_or_else(|| today.clone());

    validate_date(&date_from).map_err(|e| AppError::BadRequest(format!("Invalid date_from: {e}")))?;
    validate_date(&date_to).map_err(|e| AppError::BadRequest(format!("Invalid date_to: {e}")))?;

    // PERF-OPT-003: S3 HEAD первым — при HIT не обращаемся к ClickHouse вообще.
    let (cdn_url, cache_hit) = reports::fetch_report_s3(
        &app_state.redis_pool,
        &app_state.s3_client,
        &app_state.http_client,
        &app_state.config.clickhouse_url,
        &session_data.user_id,
        &date_from,
        &date_to,
        &app_state.config.s3_bucket,
        app_state.config.s3_presigned_ttl_secs,
        &app_state.config.cdn_base_url,
        app_state.config.report_max_date_ttl_secs,
    )
    .await?;

    let mut headers = HeaderMap::new();
    headers.insert(
        "X-Cache-Status",
        if cache_hit { "HIT" } else { "MISS" }.parse().unwrap(),
    );

    let body = Json(serde_json::json!({
        "user_id": session_data.user_id,
        "date_from": date_from,
        "date_to": date_to,
        "report_url": cdn_url,
    }));

    Ok((headers, body))
}
