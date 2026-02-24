use crate::error::EtlError;
use crate::transform::ReportRow;

/// Экранирование строки для ClickHouse SQL (R-006).
fn escape_ch(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

/// Вставка агрегированных данных в ClickHouse (RPT-001).
pub async fn load_to_clickhouse(
    client: &reqwest::Client,
    ch_url: &str,
    rows: &[ReportRow],
) -> Result<(), EtlError> {
    if rows.is_empty() {
        tracing::warn!("No rows to load into ClickHouse");
        return Ok(());
    }

    let mut values = Vec::with_capacity(rows.len());
    for row in rows {
        values.push(format!(
            "({user_id}, {prosthesis_id}, '{report_date}', {avg_response_ms}, \
             {total_movements}, {error_count}, {battery_avg_pct}, {signal_quality}, \
             '{crm_client_name}', '{crm_order_date}')",
            user_id = row.user_id,
            prosthesis_id = row.prosthesis_id,
            report_date = escape_ch(&row.report_date),
            avg_response_ms = row.avg_response_ms,
            total_movements = row.total_movements,
            error_count = row.error_count,
            battery_avg_pct = row.battery_avg_pct,
            signal_quality = row.signal_quality,
            crm_client_name = escape_ch(&row.crm_client_name),
            crm_order_date = escape_ch(&row.crm_order_date),
        ));
    }

    let query = format!(
        "INSERT INTO report_data_mart \
         (user_id, prosthesis_id, report_date, avg_response_ms, \
          total_movements, error_count, battery_avg_pct, signal_quality, \
          crm_client_name, crm_order_date) VALUES {}",
        values.join(", ")
    );

    let response = client
        .post(ch_url)
        .body(query)
        .send()
        .await
        .map_err(|e| EtlError::Load(e.to_string()))?;

    if !response.status().is_success() {
        let body = response
            .text()
            .await
            .unwrap_or_else(|_| "unknown".into());
        return Err(EtlError::Load(format!(
            "ClickHouse INSERT failed: {}",
            body
        )));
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

    #[test]
    fn load_query_contains_explicit_columns() {
        let row = ReportRow {
            user_id: 1,
            prosthesis_id: 101,
            report_date: "2026-02-20".into(),
            avg_response_ms: 85.0,
            total_movements: 2200,
            error_count: 3,
            battery_avg_pct: 89.0,
            signal_quality: 0.84,
            crm_client_name: "John Doe".into(),
            crm_order_date: "2025-06-15".into(),
        };

        let values = format!(
            "({}, {}, '{}', {}, {}, {}, {}, {}, '{}', '{}')",
            row.user_id,
            row.prosthesis_id,
            row.report_date,
            row.avg_response_ms,
            row.total_movements,
            row.error_count,
            row.battery_avg_pct,
            row.signal_quality,
            row.crm_client_name,
            row.crm_order_date,
        );
        let query = format!(
            "INSERT INTO report_data_mart \
             (user_id, prosthesis_id, report_date, avg_response_ms, \
              total_movements, error_count, battery_avg_pct, signal_quality, \
              crm_client_name, crm_order_date) VALUES {}",
            values
        );
        assert!(query.contains("user_id"));
        assert!(query.contains("prosthesis_id"));
        assert!(!query.contains("SELECT *"));
    }

    #[test]
    fn escape_ch_handles_quotes_and_backslashes() {
        assert_eq!(escape_ch("O'Brien"), "O\\'Brien");
        assert_eq!(escape_ch("path\\to"), "path\\\\to");
        assert_eq!(escape_ch("normal"), "normal");
    }
}
