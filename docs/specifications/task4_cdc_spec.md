# Спецификация реализации — Задание 4 (CDC)

> Версия: 1.0 | Дата: 2026-02-24

---

## 1. Цель и границы задания

Задание реализует подсистему захвата изменений (Change Data Capture) из OLTP-базы CRM (PostgreSQL) и потоковую доставку данных в OLAP-витрину ClickHouse через Kafka. Цель — обеспечить актуальность аналитической витрины без зависимости от расписания пакетного ETL.

**Границы:**
- Debezium PostgreSQL Connector: захват изменений из таблиц `public.clients`, `public.orders` через WAL (`pgoutput`).
- Kafka: транспорт событий в топики `crm.public.clients`, `crm.public.orders`.
- ClickHouse: приём данных через `KafkaEngine` и `MaterializedView` в витрину `cdc_report_data_mart`.
- API `/reports`: переключение на CDC-витрину (`cdc_report_data_mart FINAL`).
- Дедупликация: `ReplacingMergeTree(cdc_lsn)` с использованием `FINAL` при чтении.

---

## 2. Архитектурные решения

### 2.1. Поток данных CDC

```
CRM DB (PostgreSQL, wal_level=logical)
  → Debezium PostgreSQL Connector (pgoutput, слот debezium_slot)
    → Kafka (топики: crm.public.clients, crm.public.orders)
      → ClickHouse KafkaEngine (crm_kafka_queue)
        → MaterializedView (crm_to_mart)
          → cdc_report_data_mart (ReplacingMergeTree(cdc_lsn))
```

### 2.2. Формат сообщения Debezium

```json
{
  "before": null,
  "after": {"user_id": 1, "full_name": "John Doe", ...},
  "source": {"lsn": 12345, ...},
  "op": "c"
}
```

- `op = "c"` — создание записи.
- `op = "u"` — обновление записи.
- `op = "d"` — удаление записи (не обрабатывается MaterializedView).

### 2.3. Дедупликация

- `ReplacingMergeTree(cdc_lsn)`: при фоновом слиянии ClickHouse сохраняет версию с наибольшим `cdc_lsn`.
- При чтении: `SELECT ... FROM cdc_report_data_mart FINAL` гарантирует актуальную версию без ожидания слияния (CH-005).

### 2.4. Разбор вложенного JSON в MaterializedView

- Извлечение данных из `after`: `JSONExtractRaw(payload, 'after')`.
- Фильтр операций: `WHERE op IN ('c', 'u')`.
- Версия: `JSONExtractUInt(JSONExtractRaw(payload, 'source'), 'lsn')`.

### 2.5. Переключение API

SQL-запросы в `auth/src/services/reports.rs` переключены с `report_data_mart` на `cdc_report_data_mart FINAL`.

---

## 3. Контракты интерфейсов

### 3.1. Debezium Connector REST API

**Регистрация коннектора:**
```
POST http://localhost:8083/connectors
Content-Type: application/json
Body: @debezium/connector-config.json
```

**Проверка статуса:**
```
GET http://localhost:8083/connectors/crm-postgres-connector/status
```

**Ответ (HTTP 200):**
```json
{
  "name": "crm-postgres-connector",
  "connector": {"state": "RUNNING", "worker_id": "..."},
  "tasks": [{"id": 0, "state": "RUNNING", "worker_id": "..."}]
}
```

### 3.2. Топики Kafka

| Топик | Источник | Формат |
|---|---|---|
| `crm.public.clients` | Таблица `public.clients` | JSON (Debezium envelope) |
| `crm.public.orders` | Таблица `public.orders` | JSON (Debezium envelope) |

### 3.3. API /reports (после переключения)

Запросы к API не изменяются. Внутренний SQL переключён на `cdc_report_data_mart FINAL`. Контракт HTTP-ответа остаётся прежним (см. task3_caching_spec.md §4.1).

---

## 4. Риски и меры снижения

| # | Риск | Мера снижения |
|---|---|---|
| 1 | Рассинхронизация batch- и CDC-витрины | Период параллельной работы + контрольные сверки до переключения |
| 2 | Потеря событий при перезапуске Kafka Connect | Хранение смещений в топике `connect_offsets`; слот репликации PostgreSQL сохраняет позицию |
| 3 | Дубликаты событий при повторном проигрывании | `ReplacingMergeTree(cdc_lsn)` + `SELECT ... FINAL` |
| 4 | Задержка потока изменений более 30 секунд | Мониторинг `cdc_ingested_at`; оповещение при задержке более 120 секунд |
| 5 | Коллизия портов Kafka Connect (8083) | Порт 8083 зафиксирован в таблице сервисов плана (§7) |
| 6 | Некорректный разбор вложенного JSON Debezium | Явное указание `JSONExtractRaw(payload, 'after')` в MaterializedView |

---

## 5. План тестирования

| ID теста | Описание | Метод |
|---|---|---|
| TC-CDC-001 | `GET /connectors/crm-postgres-connector/status` возвращает `state: RUNNING` | curl к Kafka Connect API (автоматизировано в [`test_05_kafka_connect`](../../scripts/smoke_test.py)) |
| TC-CDC-002 | `kafka-console-consumer --topic crm.public.clients` показывает сообщения после INSERT в PostgreSQL | kafka-console-consumer (автоматизировано в [`test_10_cdc`](../../scripts/smoke_test.py)) |
| TC-CDC-003 | INSERT в PostgreSQL → запись в `cdc_report_data_mart` менее 30 секунд | SQL: замер `now() - cdc_ingested_at` (автоматизировано в [`test_10_cdc`](../../scripts/smoke_test.py)) |
| TC-CDC-004 | Повторная отправка события → `SELECT ... FINAL` → одна запись | SQL-запрос к ClickHouse |
| TC-CDC-005 | API `/reports` возвращает данные из `cdc_report_data_mart` | Интеграционный тест |
| TC-CDC-006 | Удаление коннектора → сброс смещений → пересоздание → витрина заполняется повторно | Процедура повторного проигрывания (KF-005) |
