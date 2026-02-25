use aws_sdk_s3::Client as S3Client;
use serde::{Deserialize, Serialize};
use tower_sessions_redis_store::fred::prelude::*;

use crate::error::AppError;
use crate::services::s3;

/// Проверка формата даты YYYY-MM-DD (R-006: защита от SQL-инъекции).
pub fn validate_date(date: &str) -> Result<(), String> {
    if date.len() != 10 {
        return Err(format!("invalid date length: {date}"));
    }
    let parts: Vec<&str> = date.split('-').collect();
    if parts.len() != 3 {
        return Err(format!("invalid date format: {date}"));
    }
    for part in &parts {
        if !part.chars().all(|c| c.is_ascii_digit()) {
            return Err(format!("non-numeric date component: {date}"));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportEntry {
    pub prosthesis_id: u64,
    pub report_date: String,
    pub avg_response_ms: f64,
    pub total_movements: u64,
    pub error_count: u32,
    pub battery_avg_pct: f32,
    pub signal_quality: f32,
    pub crm_client_name: String,
    pub crm_order_date: String,
}

/// Проверка доступности данных за запрошенный период (RPT-004, PERF-OPT-003).
/// Кеширует max(report_date) в Redis с настраиваемым TTL.
pub async fn check_data_availability(
    http_client: &reqwest::Client,
    clickhouse_url: &str,
    redis_pool: &Pool,
    date_to: &str,
    max_date_ttl_secs: u64,
) -> Result<(), AppError> {
    validate_date(date_to)
        .map_err(|e| AppError::BadRequest(format!("Invalid date_to: {e}")))?;

    // PERF-OPT-003: проверяем Redis-кеш max_date.
    let cache_key = "report_max_date";
    let cached: Option<String> = redis_pool
        .get(cache_key)
        .await
        .ok();

    let max_date = if let Some(ref cached_val) = cached {
        if !cached_val.is_empty()
            && cached_val != "1970-01-01"
            && cached_val != "0000-00-00"
        {
            tracing::debug!(max_date = %cached_val, "report_max_date from Redis cache");
            cached_val.clone()
        } else {
            fetch_max_date_from_ch(http_client, clickhouse_url, redis_pool, cache_key, max_date_ttl_secs).await?
        }
    } else {
        fetch_max_date_from_ch(http_client, clickhouse_url, redis_pool, cache_key, max_date_ttl_secs).await?
    };

    if max_date.is_empty() || max_date == "1970-01-01" || max_date == "0000-00-00" {
        return Err(AppError::DataNotReady(
            "No data available in cdc_report_data_mart".into(),
        ));
    }

    if date_to > max_date.as_str() {
        return Err(AppError::DataNotReady(format!(
            "Requested date_to {} exceeds max processed date {}",
            date_to, max_date
        )));
    }

    Ok(())
}

/// Запрос max(report_date) из ClickHouse с сохранением в Redis.
async fn fetch_max_date_from_ch(
    http_client: &reqwest::Client,
    clickhouse_url: &str,
    redis_pool: &Pool,
    cache_key: &str,
    ttl_secs: u64,
) -> Result<String, AppError> {
    let query = "SELECT max(report_date) FROM cdc_report_data_mart FINAL FORMAT TabSeparated";

    let response = http_client
        .post(clickhouse_url)
        .body(query.to_string())
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("ClickHouse request: {}", e)))?;

    let body = response
        .text()
        .await
        .map_err(|e| AppError::Internal(format!("ClickHouse response: {}", e)))?;

    let max_date = body.trim().to_string();

    // Кешируем в Redis с TTL.
    let _: Result<(), _> = redis_pool
        .set(
            cache_key,
            max_date.as_str(),
            Some(Expiration::EX(ttl_secs as i64)),
            None,
            false,
        )
        .await;

    tracing::debug!(max_date = %max_date, ttl_secs, "report_max_date cached in Redis");
    Ok(max_date)
}

/// Выборка из витрины ClickHouse (RPT-002). user_id из сессии (RPT-003).
pub async fn fetch_report(
    http_client: &reqwest::Client,
    clickhouse_url: &str,
    user_id: &str,
    date_from: &str,
    date_to: &str,
) -> Result<Vec<ReportEntry>, AppError> {
    validate_date(date_from)
        .map_err(|e| AppError::BadRequest(format!("Invalid date_from: {e}")))?;
    validate_date(date_to)
        .map_err(|e| AppError::BadRequest(format!("Invalid date_to: {e}")))?;

    // R-006: user_id должен быть числовым (защита от инъекции)
    let uid: u64 = user_id.parse().map_err(|_| {
        AppError::BadRequest(format!("Invalid user_id: {user_id}"))
    })?;

    let query = format!(
        "SELECT \
            prosthesis_id, \
            report_date, \
            avg_response_ms, \
            total_movements, \
            error_count, \
            battery_avg_pct, \
            signal_quality, \
            crm_client_name, \
            crm_order_date \
         FROM cdc_report_data_mart FINAL \
         WHERE user_id = {uid} \
           AND report_date >= '{date_from}' \
           AND report_date <= '{date_to}' \
         ORDER BY report_date, prosthesis_id \
         FORMAT JSONEachRow",
    );

    let response = http_client
        .post(clickhouse_url)
        .body(query)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("ClickHouse request: {}", e)))?;

    if !response.status().is_success() {
        let body = response
            .text()
            .await
            .unwrap_or_else(|_| "unknown".into());
        return Err(AppError::Internal(format!(
            "ClickHouse query failed: {}",
            body
        )));
    }

    let body = response
        .text()
        .await
        .map_err(|e| AppError::Internal(format!("ClickHouse response: {}", e)))?;

    if body.trim().is_empty() {
        return Ok(Vec::new());
    }

    let entries: Vec<ReportEntry> = body
        .trim()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();

    Ok(entries)
}

/// Поток обработки запроса отчёта с отложенным кешированием в Minio (PERF-001, PERF-003).
///
/// 1. Формирование ключа: `reports/{user_id}/report_{date_from}_{date_to}.json`.
/// 2. Блокировка в Redis: `SET lock_key NX EX 30` (однократное выполнение).
/// 3. HEAD в Minio → объект существует?
///    - Попадание: формирование presigned URL (TTL 120 секунд) → CDN URL.
///    - Промах: SELECT из ClickHouse → PUT в Minio → presigned URL → CDN URL.
/// 4. Снятие блокировки.
///
/// Возвращает `(cdn_url, cache_hit)`.
#[allow(clippy::too_many_arguments)]
pub async fn fetch_report_s3(
    redis_pool: &Pool,
    s3_client: &S3Client,
    http_client: &reqwest::Client,
    clickhouse_url: &str,
    user_id: &str,
    date_from: &str,
    date_to: &str,
    bucket: &str,
    presigned_ttl_secs: u64,
    cdn_base_url: &str,
    max_date_ttl_secs: u64,
) -> Result<(String, bool), AppError> {
    let key = s3::object_key(user_id, date_from, date_to);
    let lock_key = format!("report_lock:{}", key);

    // --- Блокировка (однократное выполнение, §7 протокола) ---
    let acquired = s3::acquire_lock(redis_pool, &lock_key, 30).await?;
    if !acquired {
        tracing::debug!(lock_key = %lock_key, "Lock not acquired, waiting for completion");
        // Ожидание завершения генерации другим процессом, затем повторная проверка S3.
        for _ in 0..5 {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            if s3::head_object(s3_client, bucket, &key).await? {
                let url = s3::presigned_url(s3_client, bucket, &key, presigned_ttl_secs).await?;
                let cdn_url = s3::to_cdn_url(&url, cdn_base_url, bucket);
                return Ok((cdn_url, true));
            }
        }
        // Если после ожидания объект так и не появился — генерируем сами.
    }

    let result = fetch_report_s3_inner(
        s3_client,
        http_client,
        clickhouse_url,
        redis_pool,
        user_id,
        date_from,
        date_to,
        bucket,
        &key,
        presigned_ttl_secs,
        cdn_base_url,
        max_date_ttl_secs,
    )
    .await;

    // --- Снятие блокировки ---
    if acquired {
        s3::release_lock(redis_pool, &lock_key).await?;
    }

    result
}

async fn fetch_report_s3_inner(
    s3_client: &S3Client,
    http_client: &reqwest::Client,
    clickhouse_url: &str,
    redis_pool: &Pool,
    user_id: &str,
    date_from: &str,
    date_to: &str,
    bucket: &str,
    key: &str,
    presigned_ttl_secs: u64,
    cdn_base_url: &str,
    max_date_ttl_secs: u64,
) -> Result<(String, bool), AppError> {
    // --- HEAD: проверка наличия объекта в Minio ---
    let exists = s3::head_object(s3_client, bucket, key).await?;

    if exists {
        tracing::debug!(key = key, "S3 HIT: object exists");
        let url = s3::presigned_url(s3_client, bucket, key, presigned_ttl_secs).await?;
        let cdn_url = s3::to_cdn_url(&url, cdn_base_url, bucket);
        return Ok((cdn_url, true));
    }

    // --- MISS: проверка доступности данных (RPT-004) + SELECT из ClickHouse → PUT в Minio ---
    tracing::debug!(key = key, "S3 MISS: checking data availability and fetching from ClickHouse");

    check_data_availability(http_client, clickhouse_url, redis_pool, date_to, max_date_ttl_secs).await?;

    let entries = fetch_report(http_client, clickhouse_url, user_id, date_from, date_to).await?;

    let json_body = serde_json::to_vec(&entries)
        .map_err(|e| AppError::Internal(format!("JSON serialize: {}", e)))?;

    s3::put_object(s3_client, bucket, key, json_body).await?;

    let url = s3::presigned_url(s3_client, bucket, key, presigned_ttl_secs).await?;
    let cdn_url = s3::to_cdn_url(&url, cdn_base_url, bucket);

    Ok((cdn_url, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_entry_serialization_contains_domain_fields() {
        let entry = ReportEntry {
            prosthesis_id: 101,
            report_date: "2026-02-20".into(),
            avg_response_ms: 85.3,
            total_movements: 2200,
            error_count: 3,
            battery_avg_pct: 89.0,
            signal_quality: 0.84,
            crm_client_name: "John Doe".into(),
            crm_order_date: "2025-06-15".into(),
        };

        let json = serde_json::to_string(&entry).unwrap();
        assert!(json.contains("prosthesis_id"));
        assert!(json.contains("report_date"));
        assert!(json.contains("avg_response_ms"));
        assert!(!json.contains("user_id"), "RPT-003: user_id не возвращается в entry");
    }
}
