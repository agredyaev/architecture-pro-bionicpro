use std::env;
use std::fmt;

use axum::http::HeaderValue;

#[derive(Clone)]
pub struct Config {
    pub listen_addr: String,
    pub public_url: String,
    pub keycloak_url: String,
    pub keycloak_realm: String,
    pub keycloak_client_id: String,
    pub keycloak_client_secret: String,
    pub redis_url: String,
    pub database_url: String,
    pub encryption_key: String,
    pub frontend_url: String,
    pub cookie_secure: bool,
    pub db_max_connections: u32,
    pub clickhouse_url: String,
    pub report_cache_ttl_secs: u64,
    pub s3_endpoint: String,
    pub s3_bucket: String,
    pub s3_access_key: String,
    pub s3_secret_key: String,
    pub s3_presigned_ttl_secs: u64,
    pub cdn_base_url: String,
    pub report_max_date_ttl_secs: u64,
    pub rotate_session_each_request: bool,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("listen_addr", &self.listen_addr)
            .field("public_url", &self.public_url)
            .field("keycloak_url", &self.keycloak_url)
            .field("keycloak_realm", &self.keycloak_realm)
            .field("keycloak_client_id", &self.keycloak_client_id)
            .field("keycloak_client_secret", &"***")
            .field("redis_url", &"***")
            .field("database_url", &"***")
            .field("encryption_key", &"***")
            .field("frontend_url", &self.frontend_url)
            .field("cookie_secure", &self.cookie_secure)
            .field("db_max_connections", &self.db_max_connections)
            .field("clickhouse_url", &self.clickhouse_url)
            .field("report_cache_ttl_secs", &self.report_cache_ttl_secs)
            .field("s3_endpoint", &self.s3_endpoint)
            .field("s3_bucket", &self.s3_bucket)
            .field("s3_access_key", &"***")
            .field("s3_secret_key", &"***")
            .field("s3_presigned_ttl_secs", &self.s3_presigned_ttl_secs)
            .field("cdn_base_url", &self.cdn_base_url)
            .field("report_max_date_ttl_secs", &self.report_max_date_ttl_secs)
            .field("rotate_session_each_request", &self.rotate_session_each_request)
            .finish()
    }
}

impl Config {
    pub fn from_env() -> Self {
        Self {
            listen_addr: env::var("LISTEN_ADDR").unwrap_or_else(|_| "0.0.0.0:8081".into()),
            public_url: env::var("PUBLIC_URL")
                .unwrap_or_else(|_| "http://localhost:8081".into()),
            keycloak_url: env::var("KEYCLOAK_URL").expect("KEYCLOAK_URL is required"),
            keycloak_realm: env::var("KEYCLOAK_REALM").expect("KEYCLOAK_REALM is required"),
            keycloak_client_id: env::var("KEYCLOAK_CLIENT_ID")
                .expect("KEYCLOAK_CLIENT_ID is required"),
            keycloak_client_secret: env::var("KEYCLOAK_CLIENT_SECRET")
                .expect("KEYCLOAK_CLIENT_SECRET is required"),
            redis_url: env::var("REDIS_URL").expect("REDIS_URL is required"),
            database_url: env::var("DATABASE_URL").expect("DATABASE_URL is required"),
            encryption_key: env::var("ENCRYPTION_KEY").expect("ENCRYPTION_KEY is required"),
            // AUTH-004: ранняя валидация FRONTEND_URL — паника при старте с понятным сообщением,
            // а не где-то в глубине CorsLayer::new() с потерей контекста.
            frontend_url: {
                let raw = env::var("FRONTEND_URL")
                    .unwrap_or_else(|_| "http://localhost:3000".into());
                HeaderValue::from_str(&raw).unwrap_or_else(|_| {
                    panic!("FRONTEND_URL={raw:?} contains characters invalid for an HTTP header value")
                });
                raw
            },
            cookie_secure: env::var("COOKIE_SECURE")
                .map(|v| v == "true" || v == "1")
                .unwrap_or(false),
            db_max_connections: env::var("DB_MAX_CONNECTIONS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(5),
            clickhouse_url: env::var("CLICKHOUSE_URL")
                .unwrap_or_else(|_| "http://clickhouse:8123".into()),
            report_cache_ttl_secs: env::var("REPORT_CACHE_TTL_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(3600),
            s3_endpoint: env::var("S3_ENDPOINT")
                .unwrap_or_else(|_| "http://minio:9000".into()),
            s3_bucket: env::var("S3_BUCKET")
                .unwrap_or_else(|_| "reports-bucket".into()),
            s3_access_key: env::var("S3_ACCESS_KEY").expect("S3_ACCESS_KEY is required"),
            s3_secret_key: env::var("S3_SECRET_KEY").expect("S3_SECRET_KEY is required"),
            s3_presigned_ttl_secs: env::var("S3_PRESIGNED_TTL_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(120),
            cdn_base_url: env::var("CDN_BASE_URL")
                .unwrap_or_else(|_| "https://cdn.bionicpro.local".into()),
            report_max_date_ttl_secs: env::var("REPORT_MAX_DATE_TTL_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(60),
            // AUTH-003: ротация session_id по умолчанию отключена.
            // OWASP требует ротацию при логине (выполняется в /callback),
            // а не на каждый запрос. Дефолт true → false снижает Redis-запись на ~50%.
            rotate_session_each_request: env::var("ROTATE_SESSION_EACH_REQUEST")
                .map(|v| v == "true" || v == "1")
                .unwrap_or(false),
        }
    }

    pub fn redirect_url(&self) -> String {
        format!("{}/callback", self.public_url)
    }

    pub fn keycloak_issuer_url(&self) -> String {
        format!(
            "{}/realms/{}",
            self.keycloak_url, self.keycloak_realm
        )
    }

    pub fn keycloak_auth_url(&self) -> String {
        format!(
            "{}/realms/{}/protocol/openid-connect/auth",
            self.keycloak_url, self.keycloak_realm
        )
    }

    pub fn keycloak_token_url(&self) -> String {
        format!(
            "{}/realms/{}/protocol/openid-connect/token",
            self.keycloak_url, self.keycloak_realm
        )
    }

    pub fn keycloak_logout_url(&self) -> String {
        format!(
            "{}/realms/{}/protocol/openid-connect/logout",
            self.keycloak_url, self.keycloak_realm
        )
    }

    pub fn keycloak_userinfo_url(&self) -> String {
        format!(
            "{}/realms/{}/protocol/openid-connect/userinfo",
            self.keycloak_url, self.keycloak_realm
        )
    }
}
