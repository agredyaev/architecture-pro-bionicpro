use polars::prelude::*;
use postgres::{Client, NoTls};

use crate::config::validate_date;
use crate::error::EtlError;

fn build_query() -> &'static str {
    "SELECT \
        c.user_id::bigint        AS user_id, \
        o.prosthesis_id::bigint  AS prosthesis_id, \
        t.recorded_at::date      AS recorded_date, \
        t.response_ms::float8    AS response_ms, \
        t.movements::int         AS movements, \
        t.errors::int            AS errors, \
        t.battery_pct::float8    AS battery_pct, \
        t.signal_quality::float8 AS signal_quality, \
        c.full_name              AS client_name, \
        o.order_date::text       AS order_date \
     FROM public.telemetry t \
     JOIN public.orders o ON o.prosthesis_id = t.prosthesis_id \
     JOIN public.clients c ON c.id = o.client_id \
     WHERE t.recorded_at::date = $1::date"
}

/// Извлечение телеметрии из CRM за указанную дату (RPT-001).
/// PostgreSQL → Polars DataFrame.
pub fn extract_telemetry(pg_url: &str, date: &str) -> Result<DataFrame, EtlError> {
    validate_date(date)?;

    let mut client = Client::connect(pg_url, NoTls)
        .map_err(|e| EtlError::Extract(format!("pg connect: {e}")))?;

    let naive_date = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|e| EtlError::Extract(format!("date parse: {e}")))?;

    let rows = client
        .query(build_query(), &[&naive_date])
        .map_err(|e| EtlError::Extract(format!("pg query: {e}")))?;

    let mut user_ids: Vec<i64> = Vec::with_capacity(rows.len());
    let mut prosthesis_ids: Vec<i64> = Vec::with_capacity(rows.len());
    let mut recorded_dates: Vec<String> = Vec::with_capacity(rows.len());
    let mut response_ms: Vec<f64> = Vec::with_capacity(rows.len());
    let mut movements: Vec<i32> = Vec::with_capacity(rows.len());
    let mut errors: Vec<i32> = Vec::with_capacity(rows.len());
    let mut battery_pct: Vec<f64> = Vec::with_capacity(rows.len());
    let mut signal_quality: Vec<f64> = Vec::with_capacity(rows.len());
    let mut client_names: Vec<String> = Vec::with_capacity(rows.len());
    let mut order_dates: Vec<String> = Vec::with_capacity(rows.len());

    for row in &rows {
        user_ids.push(row.get("user_id"));
        prosthesis_ids.push(row.get("prosthesis_id"));
        let rd: chrono::NaiveDate = row.get("recorded_date");
        recorded_dates.push(rd.to_string());
        response_ms.push(row.get("response_ms"));
        movements.push(row.get("movements"));
        errors.push(row.get("errors"));
        battery_pct.push(row.get("battery_pct"));
        signal_quality.push(row.get("signal_quality"));
        client_names.push(row.get("client_name"));
        order_dates.push(row.get("order_date"));
    }

    let height = user_ids.len();
    let df = DataFrame::new(height, vec![
        Column::new("user_id".into(), &user_ids),
        Column::new("prosthesis_id".into(), &prosthesis_ids),
        Column::new("recorded_date".into(), &recorded_dates),
        Column::new("response_ms".into(), &response_ms),
        Column::new("movements".into(), &movements),
        Column::new("errors".into(), &errors),
        Column::new("battery_pct".into(), &battery_pct),
        Column::new("signal_quality".into(), &signal_quality),
        Column::new("client_name".into(), &client_names),
        Column::new("order_date".into(), &order_dates),
    ])
    .map_err(|e| EtlError::Extract(format!("dataframe: {e}")))?;

    tracing::info!(rows = df.height(), date, "extracted");
    Ok(df)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_contains_all_columns() {
        let q = build_query();
        for col in [
            "user_id", "prosthesis_id", "recorded_date", "response_ms",
            "movements", "errors", "battery_pct", "signal_quality",
            "client_name", "order_date",
        ] {
            assert!(q.contains(col), "missing column: {col}");
        }
    }

    #[test]
    fn query_uses_parameter_placeholder() {
        let q = build_query();
        assert!(q.contains("$1"), "query must use parameterized placeholder $1");
    }

}
