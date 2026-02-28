use std::sync::Arc;
use std::time::{Duration, Instant};

use sqlx::PgPool;
use tokio::sync::RwLock;

/// Кеш результата проверки БД (PERF-OPT-006).
/// TTL = 5 секунд — снижает количество SELECT 1 при высоких RPS.
const HEALTH_CACHE_TTL: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct HealthCache {
    inner: Arc<RwLock<HealthCacheInner>>,
}

struct HealthCacheInner {
    healthy: bool,
    checked_at: Instant,
}

impl HealthCache {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(HealthCacheInner {
                healthy: false,
                // Expired — force first check.
                checked_at: Instant::now() - HEALTH_CACHE_TTL - Duration::from_secs(1),
            })),
        }
    }
}

/// Проверка работоспособности PostgreSQL (А-005: SQL не в обработчике).
pub async fn check_db(pool: &PgPool) -> bool {
    sqlx::query("SELECT 1")
        .execute(pool)
        .await
        .is_ok()
}

/// Кешированная проверка БД (PERF-OPT-006).
/// Возвращает кешированный результат, если TTL не истёк.
pub async fn check_db_cached(cache: &HealthCache, pool: &PgPool) -> bool {
    // Fast path: read lock, check TTL.
    {
        let inner = cache.inner.read().await;
        if inner.checked_at.elapsed() < HEALTH_CACHE_TTL {
            return inner.healthy;
        }
    }

    // Slow path: execute query, update cache.
    let healthy = check_db(pool).await;
    {
        let mut inner = cache.inner.write().await;
        inner.healthy = healthy;
        inner.checked_at = Instant::now();
    }
    healthy
}
