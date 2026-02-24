use sqlx::PgPool;

/// Проверка работоспособности PostgreSQL (А-005: SQL не в обработчике).
pub async fn check_db(pool: &PgPool) -> bool {
    sqlx::query("SELECT 1")
        .execute(pool)
        .await
        .is_ok()
}
