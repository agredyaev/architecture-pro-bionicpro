#![deny(clippy::all, clippy::pedantic)]
#![allow(clippy::module_name_repetitions)]

use std::sync::Arc;
use std::time::Duration as StdDuration;

use aws_credential_types::Credentials;
use aws_sdk_s3::config::Region;
use aws_sdk_s3::Client as S3Client;
use axum::http::{header, HeaderValue};
use axum::middleware as axum_mw;
use axum::routing::{get, post};
use axum::Router;
use oauth2::basic::BasicClient;
use oauth2::{AuthUrl, ClientId, ClientSecret, RedirectUrl, TokenUrl};
use sqlx::postgres::PgPoolOptions;
use time::Duration;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_sessions::cookie::SameSite;
use tower_sessions::{Expiry, SessionManagerLayer};
use tower_sessions_redis_store::{fred::prelude::*, RedisStore};

mod config;
mod db;
mod error;
mod middleware;
mod models;
mod routes;
mod services;

use config::Config as AppConfig;
use middleware::cors::CorsConfig;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub oauth_client: Arc<BasicClient>,
    pub http_client: reqwest::Client,
    pub db_pool: sqlx::PgPool,
    pub redis_pool: Pool,
    pub s3_client: S3Client,
    pub health_cache: services::health::HealthCache,
    pub cors_config: Arc<CorsConfig>,
}

#[cfg(feature = "heap-profile")]
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

#[tokio::main]
async fn main() {
    #[cfg(feature = "heap-profile")]
    let _profiler = dhat::Profiler::new_heap();

    #[cfg(feature = "cpu-profile")]
    let pprof_guard = pprof::ProfilerGuardBuilder::default()
        .frequency(100)
        .blocklist(&["libc", "libgcc", "pthread", "vdso"])
        .build()
        .unwrap();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,auth=debug".into()),
        )
        .init();

    let config = AppConfig::from_env();
    tracing::info!(listen_addr = %config.listen_addr, "Starting auth");

    #[cfg(feature = "cpu-profile")]
    tokio::spawn(async move {
        tokio::signal::ctrl_c().await.unwrap();
        if let Ok(report) = pprof_guard.report().build() {
            let mut file = std::fs::File::create("flamegraph-cpu.svg").unwrap();
            report.flamegraph(&mut file).unwrap();
            tracing::info!("CPU Flamegraph saved to flamegraph-cpu.svg");
        }
    });

    // А-004: fail fast if dependencies are unavailable at startup.
    let db_pool = PgPoolOptions::new()
        .max_connections(config.db_max_connections)
        .connect(&config.database_url)
        .await
        .expect("Failed to connect to PostgreSQL — aborting");

    tracing::info!("PostgreSQL connection established");

    let redis_config = Config::from_url(&config.redis_url)
        .expect("Invalid REDIS_URL — aborting");
    let redis_pool = Pool::new(redis_config, None, None, None, 4)
        .expect("Failed to create Redis pool — aborting");
    let _redis_conn = redis_pool.connect();
    redis_pool
        .wait_for_connect()
        .await
        .expect("Failed to connect to Redis — aborting");

    tracing::info!("Redis connection established");

    // SEC-002: PKCE OAuth2 client.
    let oauth_client = BasicClient::new(
        ClientId::new(config.keycloak_client_id.clone()),
        Some(ClientSecret::new(config.keycloak_client_secret.clone())),
        AuthUrl::new(config.keycloak_auth_url()).expect("Invalid auth URL"),
        Some(TokenUrl::new(config.keycloak_token_url()).expect("Invalid token URL")),
    )
    .set_redirect_uri(
        RedirectUrl::new(config.redirect_url()).expect("Invalid redirect URL"),
    );

    let http_client = reqwest::Client::builder()
        .connect_timeout(StdDuration::from_secs(5))
        .timeout(StdDuration::from_secs(10))
        .build()
        .expect("Failed to build HTTP client");

    let s3_credentials = Credentials::new(
        &config.s3_access_key,
        &config.s3_secret_key,
        None,
        None,
        "env",
    );
    let s3_config = aws_sdk_s3::Config::builder()
        .behavior_version_latest()
        .region(Region::new("us-east-1"))
        .endpoint_url(&config.s3_endpoint)
        .credentials_provider(s3_credentials)
        .force_path_style(true)
        .build();
    let s3_client = S3Client::from_conf(s3_config);

    tracing::info!(endpoint = %config.s3_endpoint, bucket = %config.s3_bucket, "S3 client configured");

    let cors_config = Arc::new(CorsConfig::new(&config.frontend_url));

    let app_state = Arc::new(AppState {
        config: Arc::new(config.clone()),
        oauth_client: Arc::new(oauth_client),
        http_client,
        db_pool,
        redis_pool: redis_pool.clone(),
        s3_client,
        health_cache: services::health::HealthCache::new(),
        cors_config,
    });

    // SEC-002: HttpOnly, Secure, SameSite=Strict; SEC-011: 30 min inactivity expiry.
    let session_store = RedisStore::new(redis_pool);
    let session_layer = SessionManagerLayer::new(session_store)
        .with_name("bionicpro_session")
        .with_http_only(true)
        .with_same_site(SameSite::Strict)
        .with_secure(config.cookie_secure)
        .with_expiry(Expiry::OnInactivity(Duration::minutes(30)));

    let protected_routes = Router::new()
        .route("/me", get(routes::me::me))
        .route(
            "/api/reports",
            get(routes::reports::get_reports),
        )
        .layer(axum_mw::from_fn(
            middleware::session_guard::require_role_prothetic_user,
        ))
        .route(
            "/api/{*path}",
            get(routes::proxy::proxy_to_api).post(routes::proxy::proxy_to_api),
        )
        .layer(axum_mw::from_fn_with_state(
            app_state.clone(),
            middleware::token_refresh::token_refresh,
        ))
        .layer(axum_mw::from_fn(
            middleware::session_guard::session_guard,
        ));

    let app = Router::new()
        .route("/healthz", get(routes::healthz::healthz))
        .route("/login", get(routes::login::login))
        .route("/callback", get(routes::callback::callback))
        .route("/logout", post(routes::logout::logout))
        .merge(protected_routes)
        .layer(session_layer)
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(axum_mw::from_fn_with_state(
            app_state.clone(),
            middleware::cors::cors_middleware,
        ))
        .with_state(app_state);

    let listener = tokio::net::TcpListener::bind(&config.listen_addr)
        .await
        .expect("Failed to bind listener");

    tracing::info!(addr = %config.listen_addr, "auth is ready");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("Server error");
}

async fn shutdown_signal() {
    tokio::signal::ctrl_c()
        .await
        .expect("Failed to install CTRL+C handler");
    tracing::info!("Shutdown signal received, stopping...");
}
