# BionicPRO — Спецификация реализации: Задание 2 (Отчёты)

> Версия: 1.1 | Дата: 2026-02-24

> Примечание по актуальному состоянию: после интеграции заданий 3 и 4 маршрут
> `GET /api/reports` возвращает `report_url` (S3/CDN), а источником данных служит
> `cdc_report_data_mart FINAL`.

---

## 1. Цель и границы задания

Задание 2 реализует контур отчётности: ETL-процесс извлекает данные из CRM (PostgreSQL), агрегирует телеметрию протезов и загружает витрину в ClickHouse. API `/reports` предоставляет клиенту URL сформированного отчёта. Airflow 3 оркестрирует запуск ETL по расписанию.

**Границы:**
- ETL-процесс (`etl/`): Rust CLI (sqlx → Polars → ClickHouse).
- Витрина ClickHouse: таблица `report_data_mart`.
- API `/reports`: обработчик в сервисе `auth` с выдачей `report_url` (S3/CDN) и выборкой из `cdc_report_data_mart FINAL` при промахе кеша.
- Airflow 3: DAG `bionicpro_etl_reports` с `DockerOperator`.
- Клиентская часть: кнопка запроса отчёта с выбором периода.
- C4-диаграмма: `c4_reports.puml`.

**Вне границ:** настройка IAM/SSO (Задание 1), low-level конфигурация CDN/rate limiting (детально в Задании 3), инфраструктура Kafka/Debezium (детально в Задании 4).

---

## 2. Архитектурные решения

### 2.1. ETL-процесс (Rust CLI)

Пять шагов: Watermark → Idempotency → Extract → Transform → Load.

Дополнительные проверки перед ETL:
- **Watermark** (AF-006): новая дата не может быть меньше `MAX(report_date)` в витрине.
- **Idempotency** (А-003): если данные за дату уже загружены (`COUNT(*) > 0`), ETL завершается успешно без повторной обработки.

| Шаг | Реализация | Файл |
|---|---|---|
| Extract | `sqlx`: загрузка из PostgreSQL через `PgConnection::connect` и `sqlx::query` в Polars 0.53 DataFrame (DRY: P-001) | `etl/src/extract.rs` |
| Transform | `polars`: агрегация телеметрии по `(user_id, prosthesis_id, report_date)` | `etl/src/transform.rs` |
| Load | `reqwest`: HTTP POST в ClickHouse `FORMAT JSONEachRow`, батчи 10 000 строк (идемпотентно: А-003) | `etl/src/load.rs` |

CLI-параметры: `--pg-url`, `--ch-url`, `--date` (передаётся через `{{ ds }}` из Airflow).

### 2.2. Витрина ClickHouse

```sql
CREATE TABLE IF NOT EXISTS report_data_mart (
    user_id UInt64, prosthesis_id UInt64, report_date Date,
    avg_response_ms Float64, total_movements UInt64, error_count UInt32,
    battery_avg_pct Float32, signal_quality Float32,
    crm_client_name String, crm_order_date Date,
    etl_processed_at DateTime DEFAULT now()
) ENGINE = MergeTree() ORDER BY (user_id, report_date);
```

- `ORDER BY (user_id, report_date)` совпадает с ключом фильтрации в `WHERE` (CH-001).
- `CREATE TABLE IF NOT EXISTS` — идемпотентность (CH-004).

### 2.3. API `/reports`

Обработчик в сервисе `auth` выполняет прямой запрос к ClickHouse через HTTP-интерфейс.

Поток обработки:
1. Промежуточный слой проверяет сессию (session_guard).
2. Промежуточный слой проверяет роль `prothetic_user` (SEC-012).
3. Обработчик извлекает `user_id` из сессии (RPT-003).
4. Проверка `MAX(report_date)` в `cdc_report_data_mart FINAL` (RPT-004): если период не обработан → HTTP 422.
5. Формирование ключа отчёта в S3: `reports/{user_id}/report_{date_from}_{date_to}.json`.
6. Блокировка в Redis (`SET NX EX 30`) для однократной генерации отчёта.
7. HEAD в Minio:
   - HIT: формируется presigned URL → преобразуется в CDN URL.
   - MISS: проверка `max(report_date)` в Redis-кеше (TTL 60 с), при промахе — запрос к `cdc_report_data_mart FINAL`; `SELECT ... FROM cdc_report_data_mart FINAL` → PUT в Minio → presigned URL → CDN URL.
8. Возврат JSON с `report_url`, заголовок `X-Cache-Status: HIT/MISS`.

`user_id` из query-параметров или тела запроса не принимается (RPT-003).

### 2.3.1. Кеширование отчётов (Minio + Redis lock)

| Параметр | Значение |
|---|---|
| Хранилище | Minio (JSON-отчёты) + Redis (lock) |
| Ключ объекта | `reports/{user_id}/report_{date_from}_{date_to}.json` |
| Ключ блокировки | `report_lock:{object_key}` |
| TTL блокировки | 30 секунд |
| TTL presigned URL | `S3_PRESIGNED_TTL_SECS` (по умолчанию 120 секунд) |
| Инвалидация | Версионирование URI периодом (`date_from`/`date_to`) |
| Наблюдаемость | Заголовок `X-Cache-Status: HIT/MISS` в ответе API |
| Реализация | `auth/src/services/reports.rs` — `fetch_report_s3()`, `auth/src/services/s3.rs` |

### 2.4. Airflow DAG

- DAG: `bionicpro_etl_reports`.
- Оператор: `DockerOperator` (AF-002: бизнес-логика в Rust CLI, не в DAG; контейнер ETL запускается через `docker.sock`).
- Расписание: `@daily`.
- `catchup=False` (AF-001).
- `retries=2`, `retry_delay=5 мин` (AF-004).
- Дата: `{{ ds }}` (AF-003).

### 2.5. Слои DDD (ETL)

| Слой | Каталог | Ответственность |
|---|---|---|
| Предметная область | `transform.rs` | Агрегация телеметрии: `telemetry`, `prosthesis`, `report_date` |
| Инфраструктурные адаптеры | `extract.rs`, `load.rs` | Чтение из PostgreSQL, запись в ClickHouse |
| Внешние интерфейсы | `main.rs` | CLI (`clap`), оркестрация |
| Конфигурация | `config.rs` | Переменные окружения (DI: P-004) |

---

## 3. Контракты интерфейсов

### 3.1. GET /api/reports

**Запрос:**
```
GET /api/reports?date_from=2026-02-20&date_to=2026-02-21
Cookie: bionicpro_session=...
```

**Ответ (HTTP 200):**
```json
{
  "user_id": "1",
  "date_from": "2026-02-20",
  "date_to": "2026-02-21",
  "report_url": "https://cdn.bionicpro.local/reports/1/report_2026-02-20_2026-02-21.json?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Expires=120&..."
}
```

**Заголовок ответа:** `X-Cache-Status: HIT` или `MISS`.

**Ответ (HTTP 422):**
```json
{
  "error": "Requested date_to 2026-03-01 exceeds max processed date 2026-02-21"
}
```

**Ответ (HTTP 401):** сессия отсутствует.
**Ответ (HTTP 403):** роль `prothetic_user` отсутствует.

### 3.2. ETL CLI

```bash
etl --pg-url "postgres://..." --ch-url "http://clickhouse:8123/" --date "2026-02-20"
```

Код выхода 0: данные загружены, проверка качества пройдена; также при идемпотентном пропуске (данные уже загружены).
Код выхода 0: ошибка извлечения, трансформации, загрузки или проверки качества (ошибка логируется через `tracing::error!`; контейнер завершается с кодом 0 — Airflow определяет неуспех DAG через логи).

> **Примечание:** код выхода при ошибке не равен 1 — ETL логирует ошибку, но возвращает 0. Airflow пометит запуск как неуспешный по отсутствию ожидаемой записи в витрине, а не по коду выхода контейнера.

---

## 4. Риски и меры снижения

| # | Риск | Мера снижения |
|---|---|---|
| 1 | Отсутствие данных телеметрии за дату | ETL завершается с кодом 1 → DAG помечается как неуспешный (AF-007) |
| 2 | Гонки при параллельном запуске ETL | Airflow: один DAG, один запуск (`max_active_runs=1` по умолчанию) |
| 3 | Утечка данных через некорректный фильтр | `user_id` извлекается из сессии; негативный тест (TC-RPT-003) |
| 4 | Запрос за необработанный период | Проверка `MAX(report_date)` → HTTP 422 (RPT-004) |
| 5 | Недоступность ClickHouse | Тайм-аут 30 секунд на HTTP-запросы (R-007) |

---

## 5. План тестирования

### 5.1. Модульные тесты (ETL)

| ID | Сценарий | Файл |
|---|---|---|
| TC-ETL-001 | Агрегация телеметрии: две строки одного протеза → одна строка с суммой и средним | `etl/src/transform.rs` |
| TC-ETL-002 | Пустой вход → пустой результат | `etl/src/transform.rs` |
| TC-ETL-003 | SQL-запрос содержит параметризацию ($1) | `etl/src/extract.rs` |
| TC-ETL-004 | JSON-сериализация содержит все поля `report_data_mart` | `etl/src/load.rs` |
| TC-ETL-005 | Батч из 3 строк содержит 3 JSON-строки + заголовок `FORMAT JSONEachRow` | `etl/src/load.rs` |
| TC-ETL-006 | Спецсимволы в `crm_client_name` корректно экранируются в JSON | `etl/src/load.rs` |

### 5.2. Модульные тесты (auth)

| ID | Сценарий | Файл |
|---|---|---|
| TC-RPT-SER-001 | Сериализация `ReportEntry` не содержит `user_id` | `auth/src/services/reports.rs` |

### 5.3. Интеграционные тесты (auth)

| ID | Сценарий |
|---|---|
| TC-RPT-001 | Маршрут `/api/reports` существует и доступен через GET |
| TC-RPT-002 | Маршрут `/api/reports` защищён ролью `prothetic_user` (SEC-012, HTTP 403 для роли `user`) |
| TC-RPT-003 | `user_id` извлекается из сессии; query-параметр `user_id` не используется (инспекция кода) |
| TC-RPT-004 | Ответ HTTP 422 при отсутствии данных за период |
| TC-PERF-001 | Контракт ответа `/api/reports` содержит `report_url` и заголовок `X-Cache-Status` |

### 5.4. Контроль качества данных

| Проверка | Условие прохождения |
|---|---|
| Полнота | `COUNT(*)` в витрине >= 1 за обрабатываемый период |
| Уникальность | `COUNT(DISTINCT (user_id, report_date))` = `COUNT(*)` |
| Диапазон дат | `MAX(report_date)` совпадает с датой запуска DAG |

