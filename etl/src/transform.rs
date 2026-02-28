use polars::prelude::*;
use serde::Serialize;

use crate::error::EtlError;

#[derive(Debug, Serialize)]
pub struct ReportRow<'a> {
    pub user_id: u64,
    pub prosthesis_id: u64,
    pub report_date: &'a str,
    pub avg_response_ms: f64,
    pub total_movements: u64,
    pub error_count: u32,
    pub battery_avg_pct: f32,
    pub signal_quality: f32,
    pub crm_client_name: &'a str,
    pub crm_order_date: &'a str,
}

/// Агрегация телеметрии: группировка по (user_id, prosthesis_id, report_date) (RPT-001).
pub fn transform(df: DataFrame) -> Result<Vec<ReportRow<'static>>, EtlError> {
    if df.height() == 0 {
        tracing::warn!("Empty DataFrame, nothing to transform");
        return Ok(Vec::new());
    }

    let aggregated = Box::leak(Box::new(df
        .lazy()
        .with_column(
            col("recorded_date").cast(DataType::String).alias("report_date"),
        )
        .group_by([col("user_id"), col("prosthesis_id"), col("report_date")])
        .agg([
            col("response_ms").mean().alias("avg_response_ms"),
            col("movements").sum().alias("total_movements"),
            col("errors").sum().alias("error_count"),
            col("battery_pct").mean().alias("battery_avg_pct"),
            col("signal_quality").mean().alias("signal_quality_avg"),
            col("client_name").first().alias("crm_client_name"),
            col("order_date").first().alias("crm_order_date"),
        ])
        .collect()
        .map_err(|e| EtlError::Transform(e.to_string()))?));

    // --- Pre-cast columns once before the loop (PERF-OPT-001) ---
    let cast_col = |name: &str, dtype: &DataType| -> Result<Column, EtlError> {
        aggregated
            .column(name)
            .map_err(|e| EtlError::Transform(format!("{name}: {e}")))?
            .cast(dtype)
            .map_err(|e| EtlError::Transform(format!("{name} cast: {e}")))
    };

    let user_id_col = cast_col("user_id", &DataType::Int64)?;
    let user_id_arr = user_id_col.i64()
        .map_err(|e| EtlError::Transform(format!("user_id: {e}")))?;

    let prosthesis_id_col = cast_col("prosthesis_id", &DataType::Int64)?;
    let prosthesis_id_arr = prosthesis_id_col.i64()
        .map_err(|e| EtlError::Transform(format!("prosthesis_id: {e}")))?;

    let total_movements_col = cast_col("total_movements", &DataType::Int64)?;
    let total_movements_arr = total_movements_col.i64()
        .map_err(|e| EtlError::Transform(format!("total_movements: {e}")))?;

    let error_count_col = cast_col("error_count", &DataType::Int64)?;
    let error_count_arr = error_count_col.i64()
        .map_err(|e| EtlError::Transform(format!("error_count: {e}")))?;

    let avg_response_ms_col = cast_col("avg_response_ms", &DataType::Float64)?;
    let avg_response_ms_arr = avg_response_ms_col.f64()
        .map_err(|e| EtlError::Transform(format!("avg_response_ms: {e}")))?;

    let battery_avg_pct_col = cast_col("battery_avg_pct", &DataType::Float64)?;
    let battery_avg_pct_arr = battery_avg_pct_col.f64()
        .map_err(|e| EtlError::Transform(format!("battery_avg_pct: {e}")))?;

    let signal_quality_col = cast_col("signal_quality_avg", &DataType::Float64)?;
    let signal_quality_arr = signal_quality_col.f64()
        .map_err(|e| EtlError::Transform(format!("signal_quality_avg: {e}")))?;

    let report_date_arr = aggregated.column("report_date")
        .map_err(|e| EtlError::Transform(format!("report_date: {e}")))?
        .str()
        .map_err(|e| EtlError::Transform(format!("report_date: {e}")))?;

    let crm_client_name_arr = aggregated.column("crm_client_name")
        .map_err(|e| EtlError::Transform(format!("crm_client_name: {e}")))?
        .str()
        .map_err(|e| EtlError::Transform(format!("crm_client_name: {e}")))?;

    let crm_order_date_arr = aggregated.column("crm_order_date")
        .map_err(|e| EtlError::Transform(format!("crm_order_date: {e}")))?
        .str()
        .map_err(|e| EtlError::Transform(format!("crm_order_date: {e}")))?;

    // --- Build rows from pre-cast typed arrays ---
    let mut result = Vec::with_capacity(aggregated.height());
    for i in 0..aggregated.height() {
        let row = ReportRow {
            user_id: user_id_arr.get(i)
                .ok_or_else(|| EtlError::Transform(format!("user_id[{i}]: null")))? as u64,
            prosthesis_id: prosthesis_id_arr.get(i)
                .ok_or_else(|| EtlError::Transform(format!("prosthesis_id[{i}]: null")))? as u64,
            report_date: report_date_arr.get(i).unwrap_or(""),
            avg_response_ms: avg_response_ms_arr.get(i).unwrap_or(0.0),
            total_movements: total_movements_arr.get(i)
                .ok_or_else(|| EtlError::Transform(format!("total_movements[{i}]: null")))? as u64,
            error_count: error_count_arr.get(i)
                .ok_or_else(|| EtlError::Transform(format!("error_count[{i}]: null")))? as u32,
            battery_avg_pct: battery_avg_pct_arr.get(i).unwrap_or(0.0) as f32,
            signal_quality: signal_quality_arr.get(i).unwrap_or(0.0) as f32,
            crm_client_name: crm_client_name_arr.get(i).unwrap_or(""),
            crm_order_date: crm_order_date_arr.get(i).unwrap_or(""),
        };
        result.push(row);
    }

    tracing::info!(count = result.len(), "Transformed rows");
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_df() -> DataFrame {
        DataFrame::new(2, vec![
            Column::new("user_id".into(), &[1i64, 1i64]),
            Column::new("prosthesis_id".into(), &[101i64, 101i64]),
            Column::new("recorded_date".into(), &["2026-02-20", "2026-02-20"]),
            Column::new("response_ms".into(), &[80.0f64, 90.0f64]),
            Column::new("movements".into(), &[1000i32, 1200i32]),
            Column::new("errors".into(), &[2i32, 1i32]),
            Column::new("battery_pct".into(), &[90.0f64, 88.0f64]),
            Column::new("signal_quality".into(), &[0.85f64, 0.83f64]),
            Column::new("client_name".into(), &["John Doe", "John Doe"]),
            Column::new("order_date".into(), &["2025-06-15", "2025-06-15"]),
        ])
        .unwrap()
    }

    #[test]
    fn transform_aggregates_telemetry_by_prosthesis() {
        let result = transform(sample_df()).unwrap();
        assert_eq!(result.len(), 1, "Две строки одного протеза обязаны агрегироваться в одну");
        assert_eq!(result[0].user_id, 1);
        assert_eq!(result[0].prosthesis_id, 101);
        assert!((result[0].avg_response_ms - 85.0).abs() < 0.01);
        assert_eq!(result[0].total_movements, 2200);
        assert_eq!(result[0].error_count, 3);
    }

    #[test]
    fn transform_empty_input_returns_empty() {
        let df = DataFrame::new(0, vec![
            Column::new("user_id".into(), Vec::<i64>::new()),
            Column::new("prosthesis_id".into(), Vec::<i64>::new()),
            Column::new("recorded_date".into(), Vec::<&str>::new()),
            Column::new("response_ms".into(), Vec::<f64>::new()),
            Column::new("movements".into(), Vec::<i32>::new()),
            Column::new("errors".into(), Vec::<i32>::new()),
            Column::new("battery_pct".into(), Vec::<f64>::new()),
            Column::new("signal_quality".into(), Vec::<f64>::new()),
            Column::new("client_name".into(), Vec::<&str>::new()),
            Column::new("order_date".into(), Vec::<&str>::new()),
        ])
        .unwrap();
        let result = transform(df).unwrap();
        assert!(result.is_empty());
    }
}
