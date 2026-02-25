# BionicPRO — Матрица трассируемости

> Версия: 3.2 | Дата: 2026-02-24

Матрица связывает каждое требование с артефактом реализации и тестом.

## Задание 1 — Безопасность

| Requirement_ID | Реализация | Тест |
|---|---|---|
| SEC-001 | `auth/src/routes/login.rs` — `PkceCodeChallenge::new_random_sha256()`; `auth/src/routes/callback.rs` — `set_pkce_verifier()` | TC-SEC-001: перехват запроса к Keycloak содержит `code_challenge` и `code_challenge_method=S256` |
| SEC-002 | `auth/src/main.rs` — `SessionManagerLayer` с `http_only(true)`, `same_site(Strict)`, `secure(false/true)` | TC-SEC-002: заголовок `Set-Cookie` содержит `HttpOnly`, `SameSite=Strict` |
| SEC-003 | `auth/src/services/session.rs` — маркеры сохраняются в Redis через `tower-sessions` | TC-SEC-003: в ответе клиенту отсутствуют поля `access_token`, `refresh_token` |
| SEC-004 | `auth/src/services/token.rs` — `encrypt_refresh_token()` (AES-256-GCM) | TC-SEC-004: значение в Redis не совпадает с исходным refresh_token |
| SEC-005 | `auth/src/middleware/token_refresh.rs` — `is_token_expired()` → `exchange_refresh_token()` | TC-SEC-005: запрос после истечения access_token возвращает корректный ответ |
| SEC-006 | `auth/src/middleware/session_rotation.rs` — `rotate_session()` → `session.cycle_id()` | TC-SEC-006: `session_id` до и после запроса к защищённому ресурсу не совпадают |
| SEC-007 | `keycloak/realm-export.json` — `auth-otp-form` с `requirement: REQUIRED` | TC-SEC-007: вход без OTP завершается отказом |
| SEC-008 | `keycloak/realm-export.json` — `UserStorageProvider` (LDAP); `ldap/config.ldif` | TC-SEC-008: вход `john.doe` (LDAP) завершается успешно |
| SEC-009 | `keycloak/realm-export.json` — `identityProviders` (yandex); `auth/src/db/users.rs` — `upsert_yandex_profile()` | TC-SEC-009: вход через Яндекс ID создаёт запись в `yandex_profiles` |
| SEC-010 | `keycloak/realm-export.json` — `accessTokenLifespan: 120` | TC-SEC-010: декодирование JWT показывает `exp - iat = 120` |
| SEC-011 | `auth/src/main.rs` — `Expiry::OnInactivity(Duration::minutes(30))` | TC-SEC-011: cookie содержит `Max-Age=1800` |
| SEC-012 | `auth/src/middleware/session_guard.rs` — `require_role_prothetic_user()` | TC-SEC-012: пользователь с ролью `user` получает HTTP 403 |
| SEC-013 | `keycloak/realm-export.json` — `group-ldap-mapper` (`groups.dn: ou=Groups`) | TC-SEC-013: `john.doe` (группа `prothetic_user`) получает роль `prothetic_user` в JWT |

## Задание 2 — Отчёты

| Requirement_ID | Реализация | Тест |
|---|---|---|
| RPT-001 | `airflow/dags/etl_reports.py`; `etl/src/main.rs`; `clickhouse/init/01_report_data_mart.sql` | TC-RPT-DAG: DAG `bionicpro_etl_reports` содержит `@daily`, `catchup=False`, `BashOperator` |
| RPT-002 | `auth/src/routes/reports.rs`; `auth/src/services/reports.rs` — `fetch_report_s3()` (MISS: `SELECT ... FROM cdc_report_data_mart FINAL`) | TC-PERF-001: контракт `/api/reports` содержит `report_url`; повторный запрос возвращает CDN URL |
| RPT-003 | `auth/src/routes/reports.rs` — `user_id` извлекается из сессии (`get_session_data`) | TC-RPT-003: `user_id` берётся из сессии, query-параметр `user_id` не используется (инспекция кода) |
| RPT-004 | `auth/src/services/reports.rs` — `check_data_availability()` по `cdc_report_data_mart FINAL` | TC-RPT-004: запрос за необработанный период → HTTP 422 |
| RPT-005 | `frontend/src/components/ReportPage.tsx` | TC-RPT-005: кнопка отображается и формирует запрос |

## Задание 3 — Кеширование

| Requirement_ID | Реализация | Тест |
|---|---|---|
| PERF-001 | `auth/src/services/s3.rs` — `head_object()`, `presigned_url()`; `auth/src/services/reports.rs` — `fetch_report_s3()`: блокировка Redis → HEAD Minio → presigned URL (попадание) или ClickHouse → PUT Minio → presigned URL (промах) → CDN URL | TC-PERF-001: повторный запрос возвращает presigned CDN URL без обращения к ClickHouse; TC-S3-001: формат ключа `reports/{user_id}/report_{from}_{to}.json` |
| PERF-002 | `nginx/nginx.conf` — `proxy_cache reports_cache`, `proxy_cache_valid 200 60m`, `add_header X-Cache-Status $upstream_cache_status`, `proxy_set_header Host $host` | TC-PERF-002: заголовок `X-Cache-Status: HIT` при повторном запросе через Nginx; TC-NG-001: инспекция конфигурации |
| PERF-003 | Имя файла содержит период (`report_{date_from}_{date_to}.json`) → новый период = новый URI = промах кеша; `auth/src/services/s3.rs` — `object_key()` | TC-PERF-003: обновление витрины → запрос за обновлённый период → промах кеша |
| MN-001 | `docker-compose.yaml` — `minio-init`: `mc mb local/reports-bucket --ignore-existing`; команда `mc anonymous set` не используется | TC-S3-005: прямой запрос к объекту без подписи → HTTP 403 |
| MN-002 | `auth/src/services/s3.rs` — `presigned_url()` с TTL 120 секунд | TC-S3-004: URL через 121 секунду → HTTP 403 |
| MN-003 | `auth/src/services/reports.rs` — presigned URL формируется при каждом запросе через `fetch_report_s3()` | TC-PERF-001 |
| MN-004 | `docker-compose.yaml` — сервис `minio-init` выполняет начальную настройку бакета | TC-S3-005: проверка наличия `reports-bucket` и отсутствия `mc anonymous set` |
| NG-001 | `nginx/nginx.conf` — `proxy_set_header Host $host` | TC-NG-001: инспекция конфигурации |
| NG-002 | `nginx/nginx.conf` — `limit_req_zone ... rate=10r/s`, `limit_req zone=reports_limit burst=5 nodelay`, `limit_req_status 429` | TC-NG-002: инспекция конфигурации + нагрузочный тест с HTTP 429 (`scripts/smoke_test.py`) |
| NG-003 | `nginx/nginx.conf` — `autoindex off` | TC-NG-001: инспекция конфигурации |
| NG-004 | `nginx/nginx.conf` — `proxy_cache_use_stale timeout updating` | TC-NG-003: инспекция конфигурации |
| NG-005 | `nginx/nginx.conf` — `add_header X-Cache-Status $upstream_cache_status` | TC-NG-001 |

## Задание 4 — CDC

| Requirement_ID | Реализация | Тест |
|---|---|---|
| CDC-001 | `debezium/connector-config.json` — `PostgresConnector`, `pgoutput`, `slot.name: debezium_slot`; `docker-compose.kafka.yaml` — Kafka Connect (Debezium 2.5) | TC-CDC-001: `GET /connectors/crm-postgres-connector/status` → `RUNNING` (в `scripts/smoke_test.py: test_05_kafka_connect`) |
| CDC-002 | `debezium/connector-config.json` — `topic.prefix: crm`; `table.include.list: public.clients,public.orders` → топики `crm.public.clients`, `crm.public.orders` | TC-CDC-002: `kafka-console-consumer --topic crm.public.clients` → данные поступают (автоматизировано в `scripts/smoke_test.py: test_10_cdc`) |
| CDC-003 | `clickhouse/init/02_cdc_tables.sql` — `crm_kafka_queue` (`ENGINE = Kafka`); `crm_to_mart` (`MaterializedView` → `cdc_report_data_mart`); фильтр `WHERE op IN ('c', 'u')` | TC-CDC-003: INSERT в PostgreSQL → запись в `cdc_report_data_mart` менее 30 секунд (автоматизировано в `scripts/smoke_test.py: test_10_cdc`) |
| CDC-004 | `clickhouse/init/02_cdc_tables.sql` — `cdc_report_data_mart` (`ReplacingMergeTree(cdc_lsn)`); `auth/src/services/reports.rs` — `FROM cdc_report_data_mart FINAL` | TC-CDC-004: повторная отправка → `SELECT ... FINAL` → одна запись; TC-CDC-005: API возвращает данные из CDC-витрины |
| KF-001 | `docker-compose.kafka.yaml` — `KAFKA_AUTO_CREATE_TOPICS_ENABLE: true` | Инспекция конфигурации |
| KF-003 | `docker-compose.yaml` — `command: postgres -c wal_level=logical` (crm_db) | Инспекция конфигурации |
| CH-002 | `clickhouse/init/02_cdc_tables.sql` — `ENGINE = ReplacingMergeTree(cdc_lsn)` | Инспекция SQL |
| CH-005 | `auth/src/services/reports.rs` — `SELECT ... FROM cdc_report_data_mart FINAL` | Инспекция кода |

## Оптимизация производительности

| Requirement_ID | Реализация | Тест |
|---|---|---|
| PERF-OPT-001 | `etl/src/transform.rs` — pre-cast колонок до цикла, типизированный доступ через `ChunkedArray` | TC-ETL-001, TC-ETL-002 (без изменений) |
| PERF-OPT-002 | `etl/src/load.rs` — `FORMAT JSONEachRow`, батчи 10 000 строк | TC-ETL-004, TC-ETL-005, TC-ETL-006 |
| PERF-OPT-003 | `auth/src/services/reports.rs` — Redis-кеш `report_max_date` (TTL 60s); `auth/src/routes/reports.rs` — S3 HEAD перед `check_data_availability` | TC-PERF-001 |
| PERF-OPT-004 | `auth/src/routes/proxy.rs` — streaming request/response body | Существующие тесты proxy |
| PERF-OPT-005 | `auth/src/middleware/session_guard.rs`, `token_refresh.rs` — `SessionData` в request extensions; `session_rotation.rs` — `ROTATE_SESSION_EACH_REQUEST` | TC-SEC-005, TC-SEC-006 |
