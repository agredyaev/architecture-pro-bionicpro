-- Витрина отчётности (RPT-001, RPT-002)

CREATE TABLE IF NOT EXISTS report_data_mart (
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
    etl_processed_at DateTime DEFAULT now()
) ENGINE = MergeTree()
ORDER BY (user_id, report_date);
