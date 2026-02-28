use std::time::Duration;

use aws_sdk_s3::presigning::PresigningConfig;
use aws_sdk_s3::primitives::ByteStream;
use aws_sdk_s3::Client as S3Client;
use tower_sessions_redis_store::fred::prelude::*;
use tower_sessions_redis_store::fred::types::{Expiration, SetOptions};

use crate::error::AppError;

/// Формирование ключа объекта в S3 (PERF-001).
/// Формат: `reports/{user_id}/report_{date_from}_{date_to}.json`.
pub fn object_key(user_id: &str, date_from: &str, date_to: &str) -> String {
    format!("reports/{user_id}/report_{date_from}_{date_to}.json")
}

/// Проверка существования объекта в Minio через HEAD (PERF-001).
pub async fn head_object(
    s3_client: &S3Client,
    bucket: &str,
    key: &str,
) -> Result<bool, AppError> {
    use aws_sdk_s3::error::SdkError;

    match s3_client.head_object().bucket(bucket).key(key).send().await {
        Ok(_) => Ok(true),
        Err(err) => match &err {
            SdkError::ServiceError(service_err)
                if service_err.raw().status().as_u16() == 404 =>
            {
                Ok(false)
            }
            _ => Err(AppError::S3Error(format!("HEAD {}: {}", key, err))),
        },
    }
}

/// Загрузка объекта (JSON-отчёта) в Minio (PERF-001).
pub async fn put_object(
    s3_client: &S3Client,
    bucket: &str,
    key: &str,
    body: Vec<u8>,
) -> Result<(), AppError> {
    s3_client
        .put_object()
        .bucket(bucket)
        .key(key)
        .content_type("application/json")
        .body(ByteStream::from(body))
        .send()
        .await
        .map_err(|e| AppError::S3Error(format!("PUT {}: {}", key, e)))?;

    tracing::info!(bucket = bucket, key = key, "S3 object uploaded");
    Ok(())
}

/// Генерация presigned URL для объекта в Minio (PERF-003, TTL 120 секунд).
/// Возвращает URL с подписью HMAC-SHA256, пригодный для прямого скачивания.
pub async fn presigned_url(
    s3_client: &S3Client,
    bucket: &str,
    key: &str,
    ttl_secs: u64,
) -> Result<String, AppError> {
    let presigning = PresigningConfig::builder()
        .expires_in(Duration::from_secs(ttl_secs))
        .build()
        .map_err(|e| AppError::S3Error(format!("Presigning config: {}", e)))?;

    let presigned = s3_client
        .get_object()
        .bucket(bucket)
        .key(key)
        .presigned(presigning)
        .await
        .map_err(|e| AppError::S3Error(format!("Presign {}: {}", key, e)))?;

    Ok(presigned.uri().to_string())
}

/// Преобразование presigned URL Minio в CDN URL (NG-001).
/// Заменяет схему и хост на CDN-домен; путь `/{bucket}/` заменяется на `/reports/`.
/// Прямые ссылки на `minio:9000` клиенту не выдаются.
pub fn to_cdn_url(presigned_url: &str, cdn_base_url: &str, bucket: &str) -> String {
    if let Some(idx) = presigned_url.find(&format!("/{}/", bucket)) {
        let path_and_query = &presigned_url[idx + bucket.len() + 1..];
        format!("{}{}", cdn_base_url, path_and_query)
    } else {
        presigned_url.to_string()
    }
}

/// Блокировка в Redis для однократного выполнения генерации отчёта (§7 протокола).
/// `SET key NX EX 30` — если ключ существует, возвращает `false`.
pub async fn acquire_lock(
    redis_pool: &Pool,
    lock_key: &str,
    ttl_secs: u64,
) -> Result<bool, AppError> {
    let result: bool = redis_pool
        .set(
            lock_key,
            "1",
            Some(Expiration::EX(ttl_secs as i64)),
            Some(SetOptions::NX),
            false,
        )
        .await
        .unwrap_or(false);

    Ok(result)
}

/// Снятие блокировки после завершения генерации отчёта.
pub async fn release_lock(redis_pool: &Pool, lock_key: &str) -> Result<(), AppError> {
    let _: () = redis_pool
        .del(lock_key)
        .await
        .unwrap_or_default();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_key_format_matches_spec() {
        let key = object_key("42", "2026-02-01", "2026-02-28");
        assert_eq!(key, "reports/42/report_2026-02-01_2026-02-28.json");
    }

    #[test]
    fn object_key_contains_user_id_and_dates() {
        let key = object_key("100", "2026-01-01", "2026-01-31");
        assert!(key.starts_with("reports/100/"));
        assert!(key.contains("2026-01-01"));
        assert!(key.contains("2026-01-31"));
        assert!(key.ends_with(".json"));
    }

    #[test]
    fn cdn_url_replaces_minio_host() {
        let presigned = "http://minio:9000/reports-bucket/reports/42/report.json?X-Amz-Sig=abc";
        let cdn = to_cdn_url(presigned, "https://cdn.bionicpro.local", "reports-bucket");
        assert!(
            cdn.starts_with("https://cdn.bionicpro.local/reports/"),
            "CDN URL обязан начинаться с CDN-домена: {}",
            cdn
        );
        assert!(
            cdn.contains("X-Amz-Sig=abc"),
            "CDN URL обязан сохранять параметры подписи: {}",
            cdn
        );
        assert!(
            !cdn.contains("minio:9000"),
            "CDN URL запрещено содержать прямую ссылку на minio: {}",
            cdn
        );
    }

    #[test]
    fn cdn_url_preserves_query_params() {
        let presigned = "http://localhost:9000/reports-bucket/reports/1/r.json?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=key&X-Amz-Expires=120";
        let cdn = to_cdn_url(presigned, "https://cdn.bionicpro.local", "reports-bucket");
        assert!(cdn.contains("X-Amz-Algorithm=AWS4-HMAC-SHA256"));
        assert!(cdn.contains("X-Amz-Expires=120"));
    }
}
