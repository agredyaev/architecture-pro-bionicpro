use crate::error::EtlError;
use crate::transform::ReportRow;

/// Размер батча для JSONEachRow загрузки (PERF-OPT-002).
const BATCH_SIZE: usize = 10_000;

/// Вставка агрегированных данных в ClickHouse через FORMAT JSONEachRow (RPT-001, PERF-OPT-002).
pub async fn load_to_clickhouse(
    client: &reqwest::Client,
    ch_url: &str,
    rows: &[ReportRow<'_>],
) -> Result<(), EtlError> {
    if rows.is_empty() {
        tracing::warn!("No rows to load into ClickHouse");
        return Ok(());
    }

    for (batch_idx, chunk) in rows.chunks(BATCH_SIZE).enumerate() {
        let mut body = Vec::with_capacity(chunk.len() * 256 + 256);
        body.extend_from_slice(
            b"INSERT INTO report_data_mart \
             (user_id, prosthesis_id, report_date, avg_response_ms, \
              total_movements, error_count, battery_avg_pct, signal_quality, \
              crm_client_name, crm_order_date) FORMAT JSONEachRow\n",
        );

        for row in chunk {
            serde_json::to_writer(&mut body, row)
                .map_err(|e| EtlError::Load(format!("JSON serialize: {e}")))?;
            body.push(b'\n');
        }

        let response = client
            .post(ch_url)
            .body(body)
            .send()
            .await
            .map_err(|e| EtlError::Load(e.to_string()))?;

        if !response.status().is_success() {
            let resp_body = response
                .text()
                .await
                .unwrap_or_else(|_| "unknown".into());
            return Err(EtlError::Load(format!(
                "ClickHouse INSERT batch {} failed: {}",
                batch_idx, resp_body
            )));
        }

        tracing::debug!(batch = batch_idx, rows = chunk.len(), "Batch loaded");
    }

    tracing::info!(count = rows.len(), "Loaded rows into ClickHouse");
    Ok(())
}

/// Проверка идемпотентности: данные за дату уже загружены? (А-003).
/// Возвращает true если дата уже обработана — можно пропустить.
pub async fn check_already_loaded(
    client: &reqwest::Client,
    ch_url: &str,
    date: &str,
) -> Result<bool, EtlError> {
    let count = ch_query_u64(
        client,
        ch_url,
        &format!("SELECT count() FROM report_data_mart WHERE report_date = '{date}'"),
    )
    .await?;

    if count > 0 {
        tracing::info!(date = date, count = count, "Data already loaded — skipping (А-003)");
        return Ok(true);
    }

    Ok(false)
}

/// Проверка водяной отметки (AF-006): новая дата не может быть меньше предыдущей.
pub async fn verify_watermark(
    client: &reqwest::Client,
    ch_url: &str,
    date: &str,
) -> Result<(), EtlError> {
    let max_date = ch_query_str(
        client,
        ch_url,
        "SELECT max(report_date) FROM report_data_mart FORMAT TabSeparated",
    )
    .await?;

    if max_date.is_empty() || max_date == "1970-01-01" || max_date == "0000-00-00" {
        tracing::info!(date = date, "No existing data — watermark check skipped");
        return Ok(());
    }

    if date < max_date.as_str() {
        return Err(EtlError::Watermark(format!(
            "requested date {date} is earlier than max processed date {max_date}"
        )));
    }

    tracing::info!(date = date, max_date = %max_date, "Watermark check passed");
    Ok(())
}

/// Проверка качества данных после загрузки (протокол §6).
pub async fn verify_data_quality(
    client: &reqwest::Client,
    ch_url: &str,
    date: &str,
) -> Result<(), EtlError> {
    let count = ch_query_u64(
        client,
        ch_url,
        &format!("SELECT count() FROM report_data_mart WHERE report_date = '{date}'"),
    )
    .await?;

    if count == 0 {
        return Err(EtlError::Quality(format!(
            "COUNT(*) = 0 for date {date}"
        )));
    }

    let distinct = ch_query_u64(
        client,
        ch_url,
        &format!(
            "SELECT count(DISTINCT (user_id, prosthesis_id, report_date)) \
             FROM report_data_mart WHERE report_date = '{date}'"
        ),
    )
    .await?;

    if distinct != count {
        return Err(EtlError::Quality(format!(
            "uniqueness violation for date {date}: COUNT(*)={count}, COUNT(DISTINCT)={distinct}"
        )));
    }

    tracing::info!(count = count, distinct = distinct, date = date, "Data quality check passed");
    Ok(())
}

async fn ch_query_u64(
    client: &reqwest::Client,
    ch_url: &str,
    query: &str,
) -> Result<u64, EtlError> {
    let body = ch_query_str(client, ch_url, query).await?;
    body.parse()
        .map_err(|e: std::num::ParseIntError| EtlError::Load(format!("parse u64: {e}")))
}

async fn ch_query_str(
    client: &reqwest::Client,
    ch_url: &str,
    query: &str,
) -> Result<String, EtlError> {
    let resp = client
        .post(ch_url)
        .body(query.to_string())
        .send()
        .await
        .map_err(|e| EtlError::Load(e.to_string()))?;
    let body = resp.text().await.map_err(|e| EtlError::Load(e.to_string()))?;
    Ok(body.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform::ReportRow;

    fn sample_row() -> ReportRow<'static> {
        ReportRow {
            user_id: 1,
            prosthesis_id: 101,
            report_date: "2026-02-20",
            avg_response_ms: 85.0,
            total_movements: 2200,
            error_count: 3,
            battery_avg_pct: 89.0,
            signal_quality: 0.84,
            crm_client_name: "John Doe",
            crm_order_date: "2025-06-15",
        }
    }

    #[test]
    fn json_each_row_serialization_contains_all_fields() {
        let row = sample_row();
        let json = serde_json::to_string(&row).unwrap();
        assert!(json.contains("\"user_id\":1"));
        assert!(json.contains("\"prosthesis_id\":101"));
        assert!(json.contains("\"report_date\":\"2026-02-20\""));
        assert!(json.contains("\"avg_response_ms\":85.0"));
        assert!(json.contains("\"total_movements\":2200"));
        assert!(json.contains("\"error_count\":3"));
        assert!(json.contains("\"crm_client_name\":\"John Doe\""));
        assert!(!json.contains("SELECT *"));
    }

    #[test]
    fn json_each_row_batch_serialization() {
        let rows = vec![sample_row(), sample_row(), sample_row()];
        let mut body = Vec::new();
        body.extend_from_slice(
            b"INSERT INTO report_data_mart \
             (user_id, prosthesis_id, report_date, avg_response_ms, \
              total_movements, error_count, battery_avg_pct, signal_quality, \
              crm_client_name, crm_order_date) FORMAT JSONEachRow\n",
        );
        for row in &rows {
            serde_json::to_writer(&mut body, row).unwrap();
            body.push(b'\n');
        }

        let body_str = String::from_utf8(body).unwrap();
        assert!(body_str.contains("FORMAT JSONEachRow"));
        assert!(body_str.contains("user_id"));
        assert!(body_str.contains("prosthesis_id"));
        // Три JSON-строки + header
        let json_lines: Vec<&str> = body_str.lines().skip(1).filter(|l| !l.is_empty()).collect();
        assert_eq!(json_lines.len(), 3, "Batch must contain exactly 3 JSON lines");
    }

    #[test]
    fn json_serialization_special_chars() {
        let mut row = sample_row();
        row.crm_client_name = "O'Brien \"The Great\" \\test";
        let json = serde_json::to_string(&row).unwrap();
        // JSON автоматически экранирует кавычки и обратные слеши
        assert!(json.contains("O'Brien"));
        assert!(json.contains("\\\"The Great\\\""));
        assert!(json.contains("\\\\test"));
        // Проверяем что JSON валиден
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            parsed["crm_client_name"].as_str().unwrap(),
            "O'Brien \"The Great\" \\test"
        );
    }

    #[test]
    fn batch_size_constant_is_10000() {
        assert_eq!(BATCH_SIZE, 10_000, "PERF-OPT-002: batch size must be 10000");
    }
}
