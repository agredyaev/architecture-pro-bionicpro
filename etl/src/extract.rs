use polars::prelude::*;
use sqlx::{postgres::PgConnection, Connection, Row};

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

/// Извлечение телеметрии из CRM за указанную дату (RPT-001, ETL-001).
/// PostgreSQL → Polars DataFrame.
/// Использует sqlx async (устраняет двойной tokio runtime от sync postgres crate).
pub async fn extract_telemetry(pg_url: &str, date: &str) -> Result<DataFrame, EtlError> {
    validate_date(date)?;

    let mut conn = PgConnection::connect(pg_url)
        .await
        .map_err(|e| EtlError::Extract(format!("pg connect [date={date}]: {e}")))?;

    let naive_date = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|e| EtlError::Extract(format!("date parse [date={date}]: {e}")))?;

    // fetch_all: sqlx async — устраняет spawn_blocking и вложенный tokio runtime.
    let rows = sqlx::query(build_query())
        .bind(naive_date)
        .fetch_all(&mut conn)
        .await
        .map_err(|e| EtlError::Extract(format!("pg query [date={date}]: {e}")))?;

    // ETL-002: Vec::new() вместо Vec::with_capacity(8192).
    // Rust's doubling strategy даёт log2(N) реаллокаций.
    // При типичных дневных объёмах (100–5000 строк) итоговая переаллокация
    // в разы меньше фиксированного floor 8192 * 8 байт * 10 векторов = ~850 КБ.
    let mut user_ids: Vec<i64> = Vec::new();
    let mut prosthesis_ids: Vec<i64> = Vec::new();
    let mut recorded_dates: Vec<String> = Vec::new();
    let mut response_ms: Vec<f64> = Vec::new();
    let mut movements: Vec<i32> = Vec::new();
    let mut errors: Vec<i32> = Vec::new();
    let mut battery_pct: Vec<f64> = Vec::new();
    let mut signal_quality: Vec<f64> = Vec::new();
    let mut client_names: Vec<String> = Vec::new();
    let mut order_dates: Vec<String> = Vec::new();

    for row in &rows {
        user_ids.push(
            row.try_get::<i64, _>("user_id")
                .map_err(|e| EtlError::Extract(format!("user_id [date={date}]: {e}")))?,
        );
        prosthesis_ids.push(
            row.try_get::<i64, _>("prosthesis_id")
                .map_err(|e| EtlError::Extract(format!("prosthesis_id [date={date}]: {e}")))?,
        );
        let rd: chrono::NaiveDate = row
            .try_get("recorded_date")
            .map_err(|e| EtlError::Extract(format!("recorded_date [date={date}]: {e}")))?;
        recorded_dates.push(rd.to_string());
        response_ms.push(
            row.try_get::<f64, _>("response_ms")
                .map_err(|e| EtlError::Extract(format!("response_ms [date={date}]: {e}")))?,
        );
        movements.push(
            row.try_get::<i32, _>("movements")
                .map_err(|e| EtlError::Extract(format!("movements [date={date}]: {e}")))?,
        );
        errors.push(
            row.try_get::<i32, _>("errors")
                .map_err(|e| EtlError::Extract(format!("errors [date={date}]: {e}")))?,
        );
        battery_pct.push(
            row.try_get::<f64, _>("battery_pct")
                .map_err(|e| EtlError::Extract(format!("battery_pct [date={date}]: {e}")))?,
        );
        signal_quality.push(
            row.try_get::<f64, _>("signal_quality")
                .map_err(|e| EtlError::Extract(format!("signal_quality [date={date}]: {e}")))?,
        );
        client_names.push(
            row.try_get::<String, _>("client_name")
                .map_err(|e| EtlError::Extract(format!("client_name [date={date}]: {e}")))?,
        );
        order_dates.push(
            row.try_get::<String, _>("order_date")
                .map_err(|e| EtlError::Extract(format!("order_date [date={date}]: {e}")))?,
        );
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
    .map_err(|e| EtlError::Extract(format!("dataframe [date={date}]: {e}")))?;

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
