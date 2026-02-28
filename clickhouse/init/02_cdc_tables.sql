-- CDC-витрина (CDC-001, CDC-002, CDC-003, CDC-004)

-- Таблица Kafka (данные не хранятся, транзитный буфер)
CREATE TABLE IF NOT EXISTS crm_kafka_queue (
    payload String
) ENGINE = Kafka
SETTINGS
    kafka_broker_list = 'kafka:9092',
    kafka_topic_list = 'crm.public.clients,crm.public.orders',
    kafka_group_name = 'clickhouse_consumer',
    kafka_format = 'JSONEachRow';

-- Витрина CDC (ReplacingMergeTree, дедупликация по cdc_lsn)
-- CH-002: ReplacingMergeTree с колонкой версии
-- CH-001: ORDER BY совпадает с ключом фильтрации в WHERE
CREATE TABLE IF NOT EXISTS cdc_report_data_mart (
    user_id UInt64,
    prosthesis_id UInt64,
    report_date Date,
    avg_response_ms Float64,
    total_movements UInt64,
    error_count UInt32,
    battery_avg_pct Float32,
    signal_quality Float32,
    crm_client_name String,
    crm_order_date Date,
    cdc_lsn UInt64,
    cdc_ingested_at DateTime DEFAULT now()
) ENGINE = ReplacingMergeTree(cdc_lsn)
ORDER BY (user_id, report_date);

-- MaterializedView (Kafka -> витрина)
-- Фильтр: только INSERT (c) и UPDATE (u), не DELETE (d)
-- Версия для дедупликации: source.lsn
CREATE MATERIALIZED VIEW IF NOT EXISTS crm_to_mart TO cdc_report_data_mart AS
SELECT
    JSONExtractUInt(JSONExtractRaw(payload, 'after'), 'user_id')        AS user_id,
    if(JSONHas(JSONExtractRaw(payload, 'after'), 'prosthesis_id'), JSONExtractFloat(JSONExtractRaw(payload, 'after'), 'prosthesis_id'), 0) AS prosthesis_id,
    if(JSONHas(JSONExtractRaw(payload, 'after'), 'order_date'), toDate(toUInt32(JSONExtractUInt(JSONExtractRaw(payload, 'after'), 'order_date'))), toDate('1970-01-01')) AS report_date,
    0                                                                    AS avg_response_ms,
    toUInt64(0)                                                          AS total_movements,
    toUInt32(0)                                                          AS error_count,
    toFloat32(0)                                                         AS battery_avg_pct,
    toFloat32(0)                                                         AS signal_quality,
    if(JSONHas(JSONExtractRaw(payload, 'after'), 'full_name'), JSONExtractString(JSONExtractRaw(payload, 'after'), 'full_name'), '') AS crm_client_name,
    if(JSONHas(JSONExtractRaw(payload, 'after'), 'order_date'), toDate(toUInt32(JSONExtractUInt(JSONExtractRaw(payload, 'after'), 'order_date'))), toDate('1970-01-01')) AS crm_order_date,
    JSONExtractUInt(JSONExtractRaw(payload, 'source'), 'lsn')           AS cdc_lsn
FROM crm_kafka_queue
WHERE JSONExtractString(payload, 'op') IN ('c', 'u');
