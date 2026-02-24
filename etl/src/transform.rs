use polars::prelude::*;

use crate::error::EtlError;

#[derive(Debug)]
pub struct ReportRow {
    pub user_id: u64,
    pub prosthesis_id: u64,
    pub report_date: String,
    pub avg_response_ms: f64,
    pub total_movements: u64,
    pub error_count: u32,
    pub battery_avg_pct: f32,
    pub signal_quality: f32,
    pub crm_client_name: String,
    pub crm_order_date: String,
}

/// Агрегация телеметрии: группировка по (user_id, prosthesis_id, report_date) (RPT-001).
pub fn transform(df: DataFrame) -> Result<Vec<ReportRow>, EtlError> {
    if df.height() == 0 {
        tracing::warn!("Empty DataFrame, nothing to transform");
        return Ok(Vec::new());
    }

    let aggregated = df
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
        .map_err(|e| EtlError::Transform(e.to_string()))?;

    let mut result = Vec::with_capacity(aggregated.height());
    for i in 0..aggregated.height() {
        let row = ReportRow {
            user_id: get_i64(&aggregated, "user_id", i)? as u64,
            prosthesis_id: get_i64(&aggregated, "prosthesis_id", i)? as u64,
            report_date: get_str(&aggregated, "report_date", i)?,
            avg_response_ms: get_f64(&aggregated, "avg_response_ms", i)?,
            total_movements: get_i64(&aggregated, "total_movements", i)? as u64,
            error_count: get_i64(&aggregated, "error_count", i)? as u32,
            battery_avg_pct: get_f64(&aggregated, "battery_avg_pct", i)? as f32,
            signal_quality: get_f64(&aggregated, "signal_quality_avg", i)? as f32,
            crm_client_name: get_str(&aggregated, "crm_client_name", i)?,
            crm_order_date: get_str(&aggregated, "crm_order_date", i)?,
        };
        result.push(row);
    }

    tracing::info!(count = result.len(), "Transformed rows");
    Ok(result)
}


fn get_i64(df: &DataFrame, col_name: &str, idx: usize) -> Result<i64, EtlError> {
    let val = df
        .column(col_name)
        .map_err(|e| EtlError::Transform(format!("{col_name}: {e}")))?
        .cast(&DataType::Int64)
        .map_err(|e| EtlError::Transform(format!("{col_name} cast: {e}")))?;
    val.i64()
        .map_err(|e| EtlError::Transform(format!("{col_name}: {e}")))?
        .get(idx)
        .ok_or_else(|| EtlError::Transform(format!("{col_name}[{idx}]: null")))
}

fn get_f64(df: &DataFrame, col_name: &str, idx: usize) -> Result<f64, EtlError> {
    let val = df
        .column(col_name)
        .map_err(|e| EtlError::Transform(format!("{col_name}: {e}")))?
        .cast(&DataType::Float64)
        .map_err(|e| EtlError::Transform(format!("{col_name} cast: {e}")))?;
    Ok(val
        .f64()
        .map_err(|e| EtlError::Transform(format!("{col_name}: {e}")))?
        .get(idx)
        .unwrap_or(0.0))
}

fn get_str(df: &DataFrame, col_name: &str, idx: usize) -> Result<String, EtlError> {
    let val = df
        .column(col_name)
        .map_err(|e| EtlError::Transform(format!("{col_name}: {e}")))?
        .cast(&DataType::String)
        .map_err(|e| EtlError::Transform(format!("{col_name} cast: {e}")))?;
    Ok(val
        .str()
        .map_err(|e| EtlError::Transform(format!("{col_name}: {e}")))?
        .get(idx)
        .unwrap_or("")
        .to_string())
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
