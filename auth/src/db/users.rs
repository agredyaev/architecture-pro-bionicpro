use sqlx::PgPool;

use crate::error::AppError;
use crate::models::yandex_profile::YandexProfile;

/// Сохранение или обновление профиля Яндекс ID в PostgreSQL.
/// INSERT ON CONFLICT UPDATE (SEC-009).
pub async fn upsert_yandex_profile(
    pool: &PgPool,
    keycloak_user_id: &str,
    profile: &YandexProfile,
) -> Result<(), AppError> {
    sqlx::query(
        r#"
        INSERT INTO public.yandex_profiles
            (keycloak_user_id, yandex_id, login, display_name, email, avatar_url, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, now())
        ON CONFLICT (keycloak_user_id)
        DO UPDATE SET
            yandex_id = EXCLUDED.yandex_id,
            login = EXCLUDED.login,
            display_name = EXCLUDED.display_name,
            email = EXCLUDED.email,
            avatar_url = EXCLUDED.avatar_url,
            updated_at = now()
        "#,
    )
    .bind(keycloak_user_id)
    .bind(&profile.id)
    .bind(&profile.login)
    .bind(&profile.display_name)
    .bind(&profile.default_email)
    .bind(&profile.avatar_url())
    .execute(pool)
    .await?;

    tracing::info!(
        keycloak_user_id = %keycloak_user_id,
        yandex_login = %profile.login,
        "Yandex profile upserted"
    );

    Ok(())
}
