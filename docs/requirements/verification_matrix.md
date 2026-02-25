# BionicPRO — Матрица верификации

> Версия: 3.2 | Дата: 2026-02-24

Матрица определяет метод и критерий верификации для каждого требования.

## Задание 1 — Безопасность

| Requirement_ID | Метод верификации | Критерий прохождения | Инструмент |
|---|---|---|---|
| SEC-001 | Test | Запрос к Keycloak содержит параметры `code_challenge` и `code_challenge_method=S256` | Интеграционный тест: перехват HTTP-запроса к `/protocol/openid-connect/auth` |
| SEC-002 | Test, Inspection | Заголовок `Set-Cookie` содержит `HttpOnly`, `SameSite=Strict`; для production — `Secure` | curl: проверка заголовков ответа `/callback` |
| SEC-003 | Test, Analysis | Тело ответа BFF не содержит полей `access_token`, `refresh_token` | Интеграционный тест: инспекция JSON-ответов `/me`, `/api/*` |
| SEC-004 | Inspection, Test | Значение ключа сессии в Redis (поле `encrypted_refresh_token`) не совпадает с исходным refresh_token | redis-cli: GET → сравнение с исходным значением |
| SEC-005 | Test | Запрос после истечения access_token (120 секунд) возвращает HTTP 200 (обновление выполнено) | Интеграционный тест: выждать 121 секунду → запрос к `/me` |
| SEC-006 | Test | Значение cookie `bionicpro_session` изменяется после каждого запроса к защищённому маршруту | Интеграционный тест: два последовательных запроса → сравнение cookie |
| SEC-007 | Demonstration | Вход без настроенного OTP завершается экраном настройки OTP; повторный вход без OTP-кода — отказ | Ручная демонстрация через Keycloak UI |
| SEC-008 | Test, Demonstration | Вход `john.doe` (LDAP) завершается HTTP 302 → `/callback`; вход `jane.smith` (LDAP, роль `user`) → доступ к `/api/reports` → HTTP 403 | Интеграционный тест + ручная демонстрация |
| SEC-009 | Test, Demonstration | После входа через Яндекс ID таблица `yandex_profiles` содержит запись с `keycloak_user_id` | SQL: `SELECT COUNT(*) FROM yandex_profiles WHERE keycloak_user_id = $1` |
| SEC-010 | Inspection | Декодирование JWT: `exp - iat = 120` | jq: декодирование payload из base64 |
| SEC-011 | Inspection | Cookie `bionicpro_session` содержит `Max-Age=1800` | curl: инспекция заголовка `Set-Cookie` |
| SEC-012 | Test | Пользователь с ролью `user` при запросе `/api/reports` получает HTTP 403 | Интеграционный тест: вход `jane.smith` → GET `/api/reports` |
| SEC-013 | Test, Demonstration | JWT пользователя `john.doe` (LDAP-группа `prothetic_user`) содержит роль `prothetic_user` в `realm_access.roles` | jq: декодирование JWT payload |

## Задание 2 — Отчёты

| Requirement_ID | Метод верификации | Критерий прохождения | Инструмент |
|---|---|---|---|
| RPT-001 | Test, Demonstration | После запуска DAG: `SELECT COUNT(*) FROM report_data_mart` >= 1 за обрабатываемый период | SQL-запрос к ClickHouse |
| RPT-002 | Test | GET `/api/reports?date_from=...&date_to=...` возвращает HTTP 200 и JSON с полем `report_url`; в заголовке присутствует `X-Cache-Status` | Интеграционный тест |
| RPT-003 | Test, Inspection | `user_id` извлекается из серверной сессии; query-параметр `user_id` не используется при формировании ответа | Инспекция кода + интеграционный негативный сценарий |
| RPT-004 | Test | Запрос за период позже `MAX(report_date)` возвращает HTTP 422 | Интеграционный тест |
| RPT-005 | Demonstration | Кнопка «Download Report» отображается, при нажатии формирует запрос к `/api/reports` | Ручная демонстрация в браузере |

## Задание 3 — Кеширование

| Requirement_ID | Метод верификации | Критерий прохождения | Инструмент |
|---|---|---|---|
| PERF-001 | Test | Повторный запрос отчёта возвращает JSON с полем `report_url` (CDN URL); URL содержит `cdn.bionicpro.local` и параметры подписи `X-Amz-` | Интеграционный тест: два запроса → второй возвращает `X-Cache-Status: HIT` |
| PERF-002 | Test, Inspection | Заголовок `X-Cache-Status: HIT` при повторном запросе через Nginx; конфигурация содержит `proxy_cache`, `proxy_cache_valid`, `proxy_set_header Host $host` | curl: инспекция заголовков ответа; инспекция `nginx/nginx.conf` |
| PERF-003 | Analysis, Test | Имя файла содержит период: `report_{date_from}_{date_to}.json`; новый период создаёт новый URI → промах кеша | Модульный тест: `object_key()` формирует корректный ключ |
| MN-001 | Test | Прямой запрос к объекту Minio без подписи возвращает HTTP 403 | curl: `GET http://minio:9000/reports-bucket/reports/...` без параметров подписи |
| MN-002 | Test | Presigned URL с TTL 120 секунд; запрос через 121 секунду возвращает HTTP 403 | Интеграционный тест: замер времени |
| MN-003 | Inspection | Presigned URL формируется при каждом вызове `fetch_report_s3()`, не хранится в БД | Инспекция кода `auth/src/services/reports.rs` |
| MN-004 | Inspection, Test | Сервис `minio-init` создаёт `reports-bucket`; конфигурация не содержит `mc anonymous set` | Инспекция `docker-compose.yaml` + smoke-тест |
| NG-001 | Inspection | `nginx/nginx.conf` содержит `proxy_set_header Host $host` | Инспекция конфигурации |
| NG-002 | Inspection, Test | `nginx/nginx.conf` содержит `limit_req_zone` (`rate=10r/s`), `limit_req` для `/reports/` (`burst=5 nodelay`) и `limit_req_status 429`; при перегрузке часть запросов возвращает HTTP 429 | Инспекция конфигурации + нагрузочный smoke-тест (`scripts/smoke_test.py`) |
| NG-003 | Inspection | `nginx/nginx.conf` содержит `autoindex off` | Инспекция конфигурации |
| NG-004 | Inspection | `nginx/nginx.conf` содержит `proxy_cache_use_stale timeout updating` | Инспекция конфигурации |
| NG-005 | Inspection | `nginx/nginx.conf` содержит `add_header X-Cache-Status $upstream_cache_status` | Инспекция конфигурации |

## Задание 4 — CDC

| Requirement_ID | Метод верификации | Критерий прохождения | Инструмент |
|---|---|---|---|
| CDC-001 | Test | `GET /connectors/crm-postgres-connector/status` возвращает JSON с `connector.state: RUNNING` и `tasks[0].state: RUNNING` | curl: `GET http://localhost:8083/connectors/crm-postgres-connector/status` (автоматизировано в `scripts/smoke_test.py: test_05_kafka_connect`) |
| CDC-002 | Test | `kafka-console-consumer --topic crm.public.clients` показывает JSON-сообщения Debezium после `INSERT INTO public.clients` в PostgreSQL | kafka-console-consumer из контейнера Kafka (автоматизировано в `scripts/smoke_test.py: test_10_cdc`) |
| CDC-003 | Test | INSERT в PostgreSQL → запись в `cdc_report_data_mart` менее 30 секунд; `SELECT count(*) FROM cdc_report_data_mart FINAL` >= 1 | SQL: `SELECT now() - max(cdc_ingested_at) FROM cdc_report_data_mart FINAL` (автоматизировано в `scripts/smoke_test.py: test_10_cdc`) |
| CDC-004 | Test | Повторная отправка события с тем же `lsn` → `SELECT count(*) FROM cdc_report_data_mart FINAL WHERE user_id = $1 AND report_date = $2` = 1 | SQL-запрос к ClickHouse с `FINAL` |
| KF-001 | Inspection | `docker-compose.kafka.yaml` содержит `KAFKA_AUTO_CREATE_TOPICS_ENABLE: true` (исправлено для Debezium) | Инспекция конфигурации |
| KF-003 | Inspection | `docker-compose.yaml` содержит `command: postgres -c wal_level=logical` для сервиса `crm_db` | Инспекция конфигурации |
| CH-002 | Inspection | `clickhouse/init/02_cdc_tables.sql` содержит `ENGINE = ReplacingMergeTree(cdc_lsn)` | Инспекция SQL |
| CH-005 | Inspection | `auth/src/services/reports.rs` содержит `FROM cdc_report_data_mart FINAL` в запросах `check_data_availability` и `fetch_report` | Инспекция кода |

## Оптимизация производительности

| Requirement_ID | Метод верификации | Критерий прохождения | Инструмент |
|---|---|---|---|
| PERF-OPT-001 | Test | `transform_aggregates_telemetry_by_prosthesis` зелёный; pre-cast колонок до цикла (инспекция) | `cargo test` (Docker) |
| PERF-OPT-002 | Test | JSON-батч содержит корректные поля; спецсимволы экранированы; `BATCH_SIZE = 10_000` | `cargo test` (Docker) |
| PERF-OPT-003 | Test, Inspection | `check_data_availability` использует Redis-кеш `report_max_date` (TTL 60s); S3 HEAD перед ClickHouse | Инспекция кода + `cargo test` |
| PERF-OPT-004 | Inspection | `proxy_to_api` не вызывает `to_bytes()`; тело передаётся через `wrap_stream()` / `bytes_stream()` | Инспекция кода |
| PERF-OPT-005 | Test, Inspection | `get_session_data` вызывается 1 раз в цепочке middleware; `access_token_expires_at` проверяется без JWT decode | Инспекция кода + `cargo test` |
