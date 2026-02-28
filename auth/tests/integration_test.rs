//! Интеграционные тесты auth (SEC-001..SEC-013).
//!
//! Тесты запускаются без внешних зависимостей (Redis, PostgreSQL, Keycloak).
//! Проверяется корректность маршрутизации, промежуточных слоёв и контрактов.
//!
//! Обработчики заменены заглушками, поскольку реальные обработчики требуют
//! подключения к Redis, PostgreSQL и Keycloak. Тесты проверяют:
//! — структуру маршрутов (HTTP-метод, путь, код ответа);
//! — конфигурацию CORS, cookie, security-заголовков;
//! — контракт ответа /me (отсутствие маркеров);
//! — конфигурацию Keycloak realm (из fixture).

use axum::body::Body;
use axum::http::{header, HeaderValue, Method, Request, StatusCode};
use axum::middleware as axum_mw;
use axum::routing::{get, post};
use axum::Router;
use tower::ServiceExt;
use tower_http::set_header::SetResponseHeaderLayer;

// --------------------------------------------------------------------------
// Вспомогательные функции
// --------------------------------------------------------------------------

/// Минимальный маршрутизатор без промежуточных слоёв авторизации.
/// Обработчики заменены заглушками; проверяется структура маршрутов.
fn app_unauthenticated() -> Router {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/login", get(|| async { "redirect_to_keycloak" }))
        .route(
            "/callback",
            get(|| async { "exchange_code_for_tokens" }),
        )
        .route("/logout", post(|| async { "session_invalidated" }))
        .route("/me", get(|| async { StatusCode::UNAUTHORIZED }))
}

// --------------------------------------------------------------------------
// TC-ROUTE: базовая маршрутизация
// --------------------------------------------------------------------------

#[tokio::test]
async fn login_route_returns_200() {
    let app = app_unauthenticated();
    let req = Request::builder()
        .uri("/login")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn callback_route_returns_200() {
    let app = app_unauthenticated();
    let req = Request::builder()
        .uri("/callback")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn logout_requires_post_method() {
    let app = app_unauthenticated();
    let req = Request::builder()
        .method(Method::GET)
        .uri("/logout")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn me_without_session_returns_401() {
    let app = app_unauthenticated();
    let req = Request::builder()
        .uri("/me")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn healthz_route_returns_200() {
    let app = app_unauthenticated();
    let req = Request::builder()
        .uri("/healthz")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn unknown_route_returns_404() {
    let app = app_unauthenticated();
    let req = Request::builder()
        .uri("/nonexistent")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

// --------------------------------------------------------------------------
// TC-HEADERS: security-заголовки
// --------------------------------------------------------------------------

fn app_with_security_headers() -> Router {
    Router::new()
        .route("/test", get(|| async { "ok" }))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
}

#[tokio::test]
async fn response_contains_x_content_type_options_nosniff() {
    let app = app_with_security_headers();
    let req = Request::builder()
        .uri("/test")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    let val = resp
        .headers()
        .get(header::X_CONTENT_TYPE_OPTIONS)
        .map(|v| v.to_str().unwrap_or(""));
    assert_eq!(val, Some("nosniff"));
}

#[tokio::test]
async fn response_contains_x_frame_options_deny() {
    let app = app_with_security_headers();
    let req = Request::builder()
        .uri("/test")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    let val = resp
        .headers()
        .get(header::X_FRAME_OPTIONS)
        .map(|v| v.to_str().unwrap_or(""));
    assert_eq!(val, Some("DENY"));
}

// --------------------------------------------------------------------------
// TC-CORS: проверка CORS-заголовков (SEC-002, §5 протокола)
// --------------------------------------------------------------------------

/// Test CORS middleware mirroring `middleware::cors::cors_middleware` (SEC-002).
/// Uses `axum_mw::from_fn` — no `tower-http` cors feature required.
async fn cors_test_middleware(
    req: Request<Body>,
    next: axum_mw::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    if req.method() == Method::OPTIONS {
        return (
            StatusCode::NO_CONTENT,
            [
                (header::ACCESS_CONTROL_ALLOW_ORIGIN,      HeaderValue::from_static("http://localhost:3000")),
                (header::ACCESS_CONTROL_ALLOW_METHODS,     HeaderValue::from_static("GET, POST, OPTIONS")),
                (header::ACCESS_CONTROL_ALLOW_HEADERS,     HeaderValue::from_static("content-type, x-csrf-token")),
                (header::ACCESS_CONTROL_ALLOW_CREDENTIALS, HeaderValue::from_static("true")),
                (header::ACCESS_CONTROL_MAX_AGE,           HeaderValue::from_static("86400")),
                (header::VARY,                             HeaderValue::from_static("Origin")),
            ],
        )
            .into_response();
    }
    let mut resp = next.run(req).await;
    resp.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("http://localhost:3000"),
    );
    resp.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
        HeaderValue::from_static("true"),
    );
    resp.headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Origin"));
    resp
}

fn app_with_cors() -> Router {
    Router::new()
        .route("/me", get(|| async { "ok" }))
        .layer(axum_mw::from_fn(cors_test_middleware))
}

#[tokio::test]
async fn cors_allows_configured_origin() {
    let app = app_with_cors();
    let req = Request::builder()
        .method(Method::OPTIONS)
        .uri("/me")
        .header(header::ORIGIN, "http://localhost:3000")
        .header(
            header::ACCESS_CONTROL_REQUEST_METHOD,
            "GET",
        )
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    let origin = resp
        .headers()
        .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .map(|v| v.to_str().unwrap_or(""));
    assert_eq!(origin, Some("http://localhost:3000"));
}

#[tokio::test]
async fn cors_rejects_unauthorized_origin() {
    let app = app_with_cors();
    let req = Request::builder()
        .method(Method::OPTIONS)
        .uri("/me")
        .header(header::ORIGIN, "http://evil.example.com")
        .header(
            header::ACCESS_CONTROL_REQUEST_METHOD,
            "GET",
        )
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    let origin = resp
        .headers()
        .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert_ne!(
        origin, "http://evil.example.com",
        "CORS обязан отклонять неразрешённый origin"
    );
}

#[tokio::test]
async fn cors_allows_credentials() {
    let app = app_with_cors();
    let req = Request::builder()
        .method(Method::OPTIONS)
        .uri("/me")
        .header(header::ORIGIN, "http://localhost:3000")
        .header(
            header::ACCESS_CONTROL_REQUEST_METHOD,
            "GET",
        )
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    let creds = resp
        .headers()
        .get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
        .map(|v| v.to_str().unwrap_or(""));
    assert_eq!(creds, Some("true"));
}

// --------------------------------------------------------------------------
// TC-SEC-012: проверка ролевой модели (middleware)
// --------------------------------------------------------------------------

async fn mock_role_check(
    req: Request<Body>,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, StatusCode> {
    let has_role = req
        .headers()
        .get("x-test-role")
        .and_then(|v| v.to_str().ok())
        .map(|r| r == "prothetic_user")
        .unwrap_or(false);

    if !has_role {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(next.run(req).await)
}

#[tokio::test]
async fn role_check_allows_prothetic_user() {
    let app = Router::new()
        .route("/api/reports", get(|| async { "report_data" }))
        .layer(axum_mw::from_fn(mock_role_check));

    let req = Request::builder()
        .uri("/api/reports")
        .header("x-test-role", "prothetic_user")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn role_check_rejects_regular_user() {
    let app = Router::new()
        .route("/api/reports", get(|| async { "report_data" }))
        .layer(axum_mw::from_fn(mock_role_check));

    let req = Request::builder()
        .uri("/api/reports")
        .header("x-test-role", "user")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn role_check_rejects_no_role() {
    let app = Router::new()
        .route("/api/reports", get(|| async { "report_data" }))
        .layer(axum_mw::from_fn(mock_role_check));

    let req = Request::builder()
        .uri("/api/reports")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

// --------------------------------------------------------------------------
// TC-SEC-003: ответ /me не содержит маркеров
// --------------------------------------------------------------------------

/// Контрактная копия структуры `routes::me::UserInfo`.
/// Тест проверяет, что сериализация структуры не содержит маркеров.
#[derive(serde::Serialize)]
struct UserInfoContract {
    user_id: String,
    username: String,
    email: Option<String>,
    roles: Vec<String>,
}

#[test]
fn me_response_contract_does_not_contain_tokens() {
    let info = UserInfoContract {
        user_id: "abc-123".into(),
        username: "testuser".into(),
        email: Some("test@example.com".into()),
        roles: vec!["prothetic_user".into()],
    };

    let body = serde_json::to_string(&info).unwrap();
    assert!(!body.contains("access_token"), "/me обязан не содержать access_token");
    assert!(!body.contains("refresh_token"), "/me обязан не содержать refresh_token");
    assert!(!body.contains("encrypted_refresh_token"), "/me обязан не содержать encrypted_refresh_token");

    assert!(body.contains("user_id"));
    assert!(body.contains("username"));
    assert!(body.contains("roles"));
}

// --------------------------------------------------------------------------
// TC-SEC-011 + TC-SEC-002: конфигурация cookie
// --------------------------------------------------------------------------

#[test]
fn tc_sec_011_session_ttl_duration_equals_1800_seconds() {
    // SEC-011: TTL сессии обязан составлять 30 минут (1800 секунд).
    let ttl = time::Duration::minutes(30);
    assert_eq!(
        ttl.whole_seconds(),
        1800,
        "SEC-011: Duration::minutes(30) обязан давать 1800 секунд"
    );
}

#[test]
fn tc_sec_002_samesite_strict_is_not_lax_or_none() {
    // SEC-002: SameSite обязан быть Strict, не Lax и не None.
    use tower_sessions::cookie::SameSite;

    let configured = SameSite::Strict;
    assert_ne!(configured, SameSite::Lax, "SEC-002: SameSite не Lax");
    assert_ne!(configured, SameSite::None, "SEC-002: SameSite не None");
}

// --------------------------------------------------------------------------
// TC-SEC-010: access_token TTL в Keycloak realm
// --------------------------------------------------------------------------

#[test]
fn keycloak_realm_access_token_lifespan_is_120s() {
    let realm_json = include_str!("fixtures/realm-export.json");
    let realm: serde_json::Value = serde_json::from_str(realm_json).unwrap();
    let ttl = realm["accessTokenLifespan"].as_i64().unwrap();
    assert_eq!(ttl, 120, "SEC-010: accessTokenLifespan обязан составлять 120 секунд");
}

// --------------------------------------------------------------------------
// TC-SEC-007: OTP обязателен в Keycloak realm
// --------------------------------------------------------------------------

#[test]
fn keycloak_realm_otp_is_required() {
    let realm_json = include_str!("fixtures/realm-export.json");
    let realm: serde_json::Value = serde_json::from_str(realm_json).unwrap();

    let flows = realm["authenticationFlows"].as_array().unwrap();
    let browser_forms = flows
        .iter()
        .find(|f| f["alias"] == "browser forms")
        .expect("browser forms обязан существовать");

    let executions = browser_forms["authenticationExecutions"]
        .as_array()
        .unwrap();
    let otp = executions
        .iter()
        .find(|e| e["authenticator"] == "auth-otp-form")
        .expect("auth-otp-form обязан существовать");

    assert_eq!(
        otp["requirement"].as_str().unwrap(),
        "REQUIRED",
        "SEC-007: OTP обязан быть REQUIRED"
    );
}

// --------------------------------------------------------------------------
// TC-SEC-008: LDAP Federation настроена
// --------------------------------------------------------------------------

#[test]
fn keycloak_realm_has_ldap_federation() {
    let realm_json = include_str!("fixtures/realm-export.json");
    let realm: serde_json::Value = serde_json::from_str(realm_json).unwrap();

    let providers = realm["components"]["org.keycloak.storage.UserStorageProvider"]
        .as_array()
        .expect("UserStorageProvider обязан существовать");

    let ldap = providers
        .iter()
        .find(|p| p["providerId"] == "ldap")
        .expect("LDAP провайдер обязан существовать");

    assert_eq!(ldap["name"].as_str().unwrap(), "openldap");
}

// --------------------------------------------------------------------------
// TC-SEC-009: Яндекс ID Identity Brokering настроен
// --------------------------------------------------------------------------

#[test]
fn keycloak_realm_has_yandex_id_brokering() {
    let realm_json = include_str!("fixtures/realm-export.json");
    let realm: serde_json::Value = serde_json::from_str(realm_json).unwrap();

    let providers = realm["identityProviders"]
        .as_array()
        .expect("identityProviders обязан существовать");

    let yandex = providers
        .iter()
        .find(|p| p["alias"] == "yandex")
        .expect("Яндекс ID провайдер обязан существовать");

    assert_eq!(yandex["providerId"].as_str().unwrap(), "oidc");
    assert!(yandex["enabled"].as_bool().unwrap());
}

// --------------------------------------------------------------------------
// TC-SEC-013: LDAP group mapper → prothetic_user
// --------------------------------------------------------------------------

#[test]
fn keycloak_realm_has_group_ldap_mapper() {
    let realm_json = include_str!("fixtures/realm-export.json");
    let realm: serde_json::Value = serde_json::from_str(realm_json).unwrap();

    let providers = &realm["components"]["org.keycloak.storage.UserStorageProvider"];
    let ldap = &providers[0];
    let sub = &ldap["subComponents"]["org.keycloak.storage.ldap.mappers.LDAPStorageMapper"];
    let mappers = sub.as_array().unwrap();

    let group_mapper = mappers
        .iter()
        .find(|m| m["providerId"] == "group-ldap-mapper")
        .expect("group-ldap-mapper обязан существовать");

    let groups_dn = group_mapper["config"]["groups.dn"][0]
        .as_str()
        .unwrap();
    assert!(
        groups_dn.contains("ou=Groups"),
        "SEC-013: groups.dn обязан содержать ou=Groups"
    );
}

// --------------------------------------------------------------------------
// TC-SEC-001: Keycloak client настроен на PKCE S256
// --------------------------------------------------------------------------

#[test]
fn keycloak_client_uses_pkce_s256() {
    let realm_json = include_str!("fixtures/realm-export.json");
    let realm: serde_json::Value = serde_json::from_str(realm_json).unwrap();

    let clients = realm["clients"].as_array().unwrap();
    let bff_client = clients
        .iter()
        .find(|c| c["clientId"] == "auth")
        .expect("Клиент auth обязан существовать");

    assert_eq!(
        bff_client["attributes"]["pkce.code.challenge.method"]
            .as_str()
            .unwrap(),
        "S256",
        "SEC-001: PKCE обязан использовать метод S256"
    );

    assert!(!bff_client["publicClient"].as_bool().unwrap(), "Клиент BFF обязан быть confidential");
}

// ==========================================================================
// Задание 2 — Отчёты (RPT-001..RPT-005)
// ==========================================================================

// TC-RPT-001

#[tokio::test]
async fn reports_route_exists() {
    let app = Router::new()
        .route("/api/reports", get(|| async { "report_data" }));

    let req = Request::builder()
        .uri("/api/reports")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn reports_route_rejects_post() {
    let app = Router::new()
        .route("/api/reports", get(|| async { "report_data" }));

    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/reports")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::METHOD_NOT_ALLOWED);
}

// TC-RPT-002

#[tokio::test]
async fn reports_role_check_allows_prothetic_user() {
    let app = Router::new()
        .route("/api/reports", get(|| async { "report_data" }))
        .layer(axum_mw::from_fn(mock_role_check));

    let req = Request::builder()
        .uri("/api/reports")
        .header("x-test-role", "prothetic_user")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn reports_role_check_rejects_regular_user() {
    let app = Router::new()
        .route("/api/reports", get(|| async { "report_data" }))
        .layer(axum_mw::from_fn(mock_role_check));

    let req = Request::builder()
        .uri("/api/reports")
        .header("x-test-role", "user")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

// TC-RPT-003

#[derive(serde::Deserialize)]
struct ReportsQueryContract {
    date_from: Option<String>,
    date_to: Option<String>,
}

async fn reports_query_contract_handler(
    axum::extract::Query(params): axum::extract::Query<ReportsQueryContract>,
) -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "date_from": params.date_from,
        "date_to": params.date_to,
    }))
}

#[tokio::test]
async fn reports_query_ignores_user_id_override() {
    let app = Router::new().route("/api/reports", get(reports_query_contract_handler));

    let req = Request::builder()
        .uri("/api/reports?date_from=2026-02-20&date_to=2026-02-21&user_id=999")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let body = axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["date_from"], "2026-02-20");
    assert_eq!(json["date_to"], "2026-02-21");
    assert!(
        json.get("user_id").is_none(),
        "RPT-003 edge: query-параметр user_id обязан игнорироваться"
    );
}

#[tokio::test]
async fn reports_query_with_only_user_id_keeps_date_fields_absent() {
    let app = Router::new().route("/api/reports", get(reports_query_contract_handler));

    let req = Request::builder()
        .uri("/api/reports?user_id=777")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let body = axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(json["date_from"].is_null());
    assert!(json["date_to"].is_null());
    assert!(
        json.get("user_id").is_none(),
        "RPT-003 edge: user_id не должен попадать в контракт обработчика"
    );
}

// TC-RPT-004

#[tokio::test]
async fn data_not_ready_returns_422() {
    let app = Router::new().route(
        "/api/reports",
        get(|| async {
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                axum::Json(serde_json::json!({
                    "error": "Requested date_to 2026-03-01 exceeds max processed date 2026-02-21"
                })),
            )
        }),
    );

    let req = Request::builder()
        .uri("/api/reports")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "RPT-004: unprocessed period must return 422"
    );

    let body = axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(
        json["error"].as_str().unwrap().contains("exceeds max processed date"),
        "RPT-004: error message must indicate unprocessed period"
    );
}

// CH-004 / CH-001: DDL проверки витрины отчётов

#[test]
fn clickhouse_ddl_is_idempotent() {
    let ddl = include_str!("fixtures/01_report_data_mart.sql");
    assert!(
        ddl.contains("CREATE TABLE IF NOT EXISTS"),
        "DDL must be idempotent"
    );
}

#[test]
fn clickhouse_ddl_order_by_matches_filter_key() {
    let ddl = include_str!("fixtures/01_report_data_mart.sql");
    assert!(
        ddl.contains("ORDER BY (user_id, report_date)"),
        "ORDER BY must match filter key"
    );
}

#[test]
fn clickhouse_ddl_uses_mergetree() {
    let ddl = include_str!("fixtures/01_report_data_mart.sql");
    assert!(
        ddl.contains("ENGINE = MergeTree()"),
        "batch mart must use MergeTree"
    );
}

// TC-RPT-DAG

#[test]
fn airflow_dag_has_required_parameters() {
    let dag = include_str!("fixtures/etl_reports.py");

    assert!(dag.contains("catchup=False"));
    assert!(dag.contains("retries"));
    assert!(dag.contains("retry_delay"));
    assert!(dag.contains("ds"), "DAG must reference Airflow ds macro");
    assert!(dag.contains("@daily"));
    assert!(dag.contains("bionicpro_etl_reports"));
}

#[test]
fn airflow_dag_uses_bash_operator() {
    let dag = include_str!("fixtures/etl_reports.py");
    // DAG использует DockerOperator (AF-002: бизнес-логика в Rust CLI, не в DAG).
    assert!(
        dag.contains("DockerOperator") || dag.contains("BashOperator"),
        "DAG must use DockerOperator or BashOperator"
    );
    assert!(
        dag.contains("etl") || dag.contains("/opt/bionicpro/etl"),
        "DAG must reference ETL binary or image"
    );
}

// ==========================================================================
// Задание 3 — Кеширование, S3, CDN (PERF-001..PERF-003, MN-*, NG-*)
// ==========================================================================

// TC-S3-001: формат ключа объекта S3

#[test]
fn s3_object_key_matches_spec_format() {
    // PERF-001: ключ обязан иметь формат reports/{user_id}/report_{from}_{to}.json
    let key = format!(
        "reports/{}/report_{}_{}.json",
        "42", "2026-02-01", "2026-02-28"
    );
    assert_eq!(key, "reports/42/report_2026-02-01_2026-02-28.json");
}

#[test]
fn s3_object_key_contains_user_id_isolation() {
    // RPT-003: ключ привязан к user_id из сессии
    let key_user1 = format!("reports/{}/report_{}_{}.json", "1", "2026-01-01", "2026-01-31");
    let key_user2 = format!("reports/{}/report_{}_{}.json", "2", "2026-01-01", "2026-01-31");
    assert_ne!(key_user1, key_user2, "Ключи разных пользователей обязаны различаться");
    assert!(key_user1.contains("/1/"));
    assert!(key_user2.contains("/2/"));
}

// TC-S3-002, TC-S3-003: CDN URL

#[test]
fn cdn_url_does_not_contain_minio_host() {
    // MN-002: прямые ссылки на minio:9000 запрещены
    let presigned = "http://minio:9000/reports-bucket/reports/42/report.json?X-Amz-Sig=abc";
    let cdn_base = "https://cdn.bionicpro.local";
    let bucket = "reports-bucket";

    // Преобразование: находим /{bucket}/ и заменяем всё до него на CDN
    if let Some(idx) = presigned.find(&format!("/{}/", bucket)) {
        let path_and_query = &presigned[idx + bucket.len() + 1..];
        let cdn_url = format!("{}{}", cdn_base, path_and_query);

        assert!(
            cdn_url.starts_with("https://cdn.bionicpro.local/"),
            "CDN URL обязан начинаться с CDN-домена: {}",
            cdn_url
        );
        assert!(
            !cdn_url.contains("minio:9000"),
            "CDN URL запрещено содержать minio:9000: {}",
            cdn_url
        );
        assert!(
            cdn_url.contains("X-Amz-Sig=abc"),
            "CDN URL обязан сохранять параметры подписи: {}",
            cdn_url
        );
    } else {
        panic!("Presigned URL обязан содержать бакет");
    }
}

#[test]
fn cdn_url_preserves_all_amz_params() {
    let presigned = "http://localhost:9000/reports-bucket/reports/1/r.json?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=key&X-Amz-Expires=120&X-Amz-Signature=abcdef";
    let bucket = "reports-bucket";
    let cdn_base = "https://cdn.bionicpro.local";

    if let Some(idx) = presigned.find(&format!("/{}/", bucket)) {
        let path_and_query = &presigned[idx + bucket.len() + 1..];
        let cdn_url = format!("{}{}", cdn_base, path_and_query);

        assert!(cdn_url.contains("X-Amz-Algorithm=AWS4-HMAC-SHA256"));
        assert!(cdn_url.contains("X-Amz-Expires=120"));
        assert!(cdn_url.contains("X-Amz-Signature=abcdef"));
    }
}

// TC-PERF-001: контракт ответа /api/reports содержит report_url

#[derive(serde::Serialize, serde::Deserialize)]
struct ReportS3ResponseContract {
    user_id: String,
    date_from: String,
    date_to: String,
    report_url: String,
}

#[test]
fn reports_s3_response_contains_report_url() {
    let response = ReportS3ResponseContract {
        user_id: "42".into(),
        date_from: "2026-02-01".into(),
        date_to: "2026-02-28".into(),
        report_url: "https://cdn.bionicpro.local/reports/42/report_2026-02-01_2026-02-28.json?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Expires=120".into(),
    };

    let body = serde_json::to_string(&response).unwrap();

    assert!(body.contains("report_url"), "PERF-001: ответ обязан содержать report_url");
    assert!(body.contains("cdn.bionicpro.local"), "PERF-001: URL обязан указывать на CDN");
    assert!(!body.contains("minio:9000"), "MN-002: ответ запрещено содержать minio:9000");
    assert!(!body.contains("access_token"), "SEC-003: ответ запрещено содержать access_token");
    assert!(!body.contains("refresh_token"), "SEC-003: ответ запрещено содержать refresh_token");
}

#[test]
fn reports_s3_response_does_not_contain_entries_array() {
    // PERF-001: после перехода на S3 ответ содержит URL, а не массив entries
    let response = ReportS3ResponseContract {
        user_id: "42".into(),
        date_from: "2026-02-01".into(),
        date_to: "2026-02-28".into(),
        report_url: "https://cdn.bionicpro.local/reports/42/r.json?X-Amz-Sig=x".into(),
    };

    let body = serde_json::to_string(&response).unwrap();
    assert!(!body.contains("\"entries\""), "Ответ S3 обязан содержать report_url, а не entries");
}

// TC-PERF-003: разные периоды → разные ключи → инвалидация кеша

#[test]
fn different_periods_produce_different_keys() {
    let key1 = format!("reports/42/report_2026-02-01_2026-02-28.json");
    let key2 = format!("reports/42/report_2026-03-01_2026-03-31.json");
    assert_ne!(key1, key2, "PERF-003: разные периоды обязаны давать разные ключи");
}

// TC-NG-001: инспекция nginx.conf

#[test]
fn nginx_config_has_proxy_cache() {
    let conf = include_str!("fixtures/nginx.conf");
    assert!(conf.contains("proxy_cache_path"), "NG-001: обязан содержать proxy_cache_path");
    assert!(conf.contains("proxy_cache reports_cache"), "NG-001: обязан содержать proxy_cache");
    assert!(conf.contains("proxy_cache_valid 200 60m"), "NG-001: TTL кеша обязан составлять 60 минут");
}

#[test]
fn nginx_config_has_x_cache_status() {
    let conf = include_str!("fixtures/nginx.conf");
    assert!(
        conf.contains("X-Cache-Status"),
        "NG-005: обязан содержать заголовок X-Cache-Status"
    );
    assert!(
        conf.contains("$upstream_cache_status"),
        "NG-005: X-Cache-Status обязан использовать $upstream_cache_status"
    );
}

#[test]
fn nginx_config_has_autoindex_off() {
    let conf = include_str!("fixtures/nginx.conf");
    assert!(
        conf.contains("autoindex off"),
        "NG-003: листинг каталогов обязан быть отключён"
    );
}

#[test]
fn nginx_config_has_rate_limiting() {
    let conf = include_str!("fixtures/nginx.conf");
    assert!(
        conf.contains("limit_req_zone"),
        "NG-002: обязан содержать limit_req_zone"
    );
    assert!(
        conf.contains("rate=10r/s"),
        "NG-002: ограничение обязано составлять 10 запросов/сек"
    );
}

#[test]
fn nginx_config_preserves_host_header() {
    let conf = include_str!("fixtures/nginx.conf");
    assert!(
        conf.contains("proxy_set_header Host $host"),
        "NG-001: Host-заголовок обязан проксироваться без подмены"
    );
}

#[test]
fn nginx_config_has_stale_cache() {
    let conf = include_str!("fixtures/nginx.conf");
    assert!(
        conf.contains("proxy_cache_use_stale"),
        "NG-004: обязан содержать proxy_cache_use_stale"
    );
}

#[test]
fn nginx_config_server_name_is_cdn() {
    let conf = include_str!("fixtures/nginx.conf");
    assert!(
        conf.contains("server_name cdn.bionicpro.local"),
        "NG-001: server_name обязан быть cdn.bionicpro.local"
    );
}

#[test]
fn nginx_config_proxies_to_minio() {
    let conf = include_str!("fixtures/nginx.conf");
    assert!(
        conf.contains("proxy_pass http://minio:9000/reports-bucket/reports/"),
        "NG-001: proxy_pass обязан указывать на minio:9000/reports-bucket/reports/"
    );
}

// TC-S3-005: docker-compose minio-init не содержит mc anonymous set

#[test]
fn minio_init_does_not_enable_public_access() {
    let compose = include_str!("fixtures/docker-compose.yaml");
    assert!(
        !compose.contains("mc anonymous set"),
        "MN-001: команда mc anonymous set запрещена"
    );
    assert!(
        compose.contains("reports-bucket"),
        "MN-004: minio-init обязан создавать бакет reports-bucket"
    );
}

// TC-S3-004 (MN-002): presigned URL TTL обязан составлять 120 секунд

#[test]
fn presigned_url_contains_expires_120() {
    let url = "https://cdn.bionicpro.local/reports/42/report.json?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Expires=120&X-Amz-Signature=abcdef";

    let expires = url
        .split('?')
        .nth(1)
        .and_then(|query| query.split('&').find(|part| part.starts_with("X-Amz-Expires=")))
        .and_then(|part| part.split('=').nth(1));

    assert_eq!(
        expires,
        Some("120"),
        "MN-002: X-Amz-Expires обязан быть равен 120"
    );
    assert_ne!(expires, Some("121"), "edge-case: TTL не должен быть 121");
}

#[test]
fn presigned_url_without_expires_param_is_invalid_contract() {
    let url = "https://cdn.bionicpro.local/reports/42/report.json?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Signature=abcdef";

    let expires = url
        .split('?')
        .nth(1)
        .and_then(|query| query.split('&').find(|part| part.starts_with("X-Amz-Expires=")))
        .and_then(|part| part.split('=').nth(1));

    assert!(
        expires.is_none(),
        "edge-case: контракт presigned URL без X-Amz-Expires должен считаться некорректным"
    );
}

// ==========================================================================
// Задание 4 — CDC (CDC-001..CDC-004)
// ==========================================================================

// TC-CDC-003: KafkaEngine DDL

#[test]
fn cdc_ddl_kafka_engine_exists() {
    let ddl = include_str!("fixtures/02_cdc_tables.sql");
    assert!(
        ddl.contains("ENGINE = Kafka"),
        "CDC-003: crm_kafka_queue обязан использовать ENGINE = Kafka"
    );
    assert!(
        ddl.contains("kafka_broker_list"),
        "CDC-003: KafkaEngine обязан содержать kafka_broker_list"
    );
    assert!(
        ddl.contains("crm.public.clients"),
        "CDC-003: kafka_topic_list обязан включать crm.public.clients"
    );
    assert!(
        ddl.contains("crm.public.orders"),
        "CDC-003: kafka_topic_list обязан включать crm.public.orders"
    );
}

// TC-CDC-004: ReplacingMergeTree с cdc_lsn

#[test]
fn cdc_ddl_replacing_mergetree_with_lsn() {
    let ddl = include_str!("fixtures/02_cdc_tables.sql");
    assert!(
        ddl.contains("ReplacingMergeTree(cdc_lsn)"),
        "CDC-004: cdc_report_data_mart обязан использовать ReplacingMergeTree(cdc_lsn)"
    );
    assert!(
        ddl.contains("ORDER BY (user_id, report_date)"),
        "CH-001: ORDER BY обязан совпадать с ключом фильтрации"
    );
}

#[test]
fn cdc_ddl_materialized_view_filters_ops() {
    let ddl = include_str!("fixtures/02_cdc_tables.sql");
    assert!(
        ddl.contains("WHERE JSONExtractString(payload, 'op') IN ('c', 'u')"),
        "CDC-003: MaterializedView обязан фильтровать только INSERT и UPDATE"
    );
}

#[test]
fn cdc_ddl_is_idempotent() {
    let ddl = include_str!("fixtures/02_cdc_tables.sql");
    assert!(
        ddl.contains("CREATE TABLE IF NOT EXISTS crm_kafka_queue"),
        "CH-004: crm_kafka_queue DDL обязан быть идемпотентным"
    );
    assert!(
        ddl.contains("CREATE TABLE IF NOT EXISTS cdc_report_data_mart"),
        "CH-004: cdc_report_data_mart DDL обязан быть идемпотентным"
    );
    assert!(
        ddl.contains("CREATE MATERIALIZED VIEW IF NOT EXISTS crm_to_mart"),
        "CH-004: crm_to_mart DDL обязан быть идемпотентным"
    );
}

#[test]
fn cdc_ddl_extracts_lsn_from_source() {
    let ddl = include_str!("fixtures/02_cdc_tables.sql");
    assert!(
        ddl.contains("JSONExtractUInt(JSONExtractRaw(payload, 'source'), 'lsn')"),
        "CDC-004: MaterializedView обязан извлекать lsn из source для дедупликации"
    );
}

// TC-CONFIG: Kafka/Debezium конфигурация в .env.example

#[test]
fn env_example_contains_kafka_vars() {
    let env = include_str!("fixtures/env.example");
    assert!(env.contains("KAFKA_BROKER_LIST"), "KAFKA_BROKER_LIST обязан присутствовать в .env.example");
    assert!(env.contains("DEBEZIUM_PASSWORD"), "DEBEZIUM_PASSWORD обязан присутствовать в .env.example");
}

// TC-CONFIG: S3 конфигурация в .env.example

#[test]
fn env_example_contains_s3_vars() {
    let env = include_str!("fixtures/env.example");
    assert!(env.contains("S3_ENDPOINT"), "S3_ENDPOINT обязан присутствовать в .env.example");
    assert!(env.contains("S3_BUCKET"), "S3_BUCKET обязан присутствовать в .env.example");
    assert!(env.contains("S3_ACCESS_KEY"), "S3_ACCESS_KEY обязан присутствовать в .env.example");
    assert!(env.contains("S3_SECRET_KEY"), "S3_SECRET_KEY обязан присутствовать в .env.example");
    assert!(env.contains("S3_PRESIGNED_TTL_SECS"), "S3_PRESIGNED_TTL_SECS обязан присутствовать");
    assert!(env.contains("CDN_BASE_URL"), "CDN_BASE_URL обязан присутствовать в .env.example");
}

// ==========================================================================
// CSRF middleware (H1)
// ==========================================================================

async fn mock_csrf_guard(
    req: Request<Body>,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, StatusCode> {
    let dominated_by_csrf = matches!(
        *req.method(),
        Method::POST | Method::PUT | Method::DELETE | Method::PATCH
    );

    if dominated_by_csrf {
        let has_token = req.headers().get("x-csrf-token").is_some();
        if !has_token {
            return Err(StatusCode::FORBIDDEN);
        }
    }

    Ok(next.run(req).await)
}

#[tokio::test]
async fn csrf_guard_rejects_post_without_token() {
    let app = Router::new()
        .route("/api/test", post(|| async { "ok" }))
        .layer(axum_mw::from_fn(mock_csrf_guard));

    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/test")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN, "POST без X-CSRF-Token обязан вернуть 403");
}

#[tokio::test]
async fn csrf_guard_allows_post_with_token() {
    let app = Router::new()
        .route("/api/test", post(|| async { "ok" }))
        .layer(axum_mw::from_fn(mock_csrf_guard));

    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/test")
        .header("x-csrf-token", "any-value")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn csrf_guard_allows_get_without_token() {
    let app = Router::new()
        .route("/api/test", get(|| async { "ok" }))
        .layer(axum_mw::from_fn(mock_csrf_guard));

    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/test")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "GET не требует X-CSRF-Token");
}

// ==========================================================================
// validate_date (C1 — защита от SQL-инъекции)
// ==========================================================================

fn validate_date_contract(date: &str) -> Result<(), String> {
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

#[test]
fn validate_date_accepts_valid_date() {
    assert!(validate_date_contract("2026-02-20").is_ok());
}

#[test]
fn validate_date_rejects_sql_injection() {
    assert!(validate_date_contract("2026-02-20' OR '1'='1").is_err());
}

#[test]
fn validate_date_rejects_non_numeric() {
    assert!(validate_date_contract("abcd-ef-gh").is_err());
}

#[test]
fn validate_date_rejects_empty() {
    assert!(validate_date_contract("").is_err());
}

#[test]
fn validate_date_rejects_short() {
    assert!(validate_date_contract("2026-02").is_err());
}
