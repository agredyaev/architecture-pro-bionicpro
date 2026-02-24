#![deny(clippy::all, clippy::pedantic)]
#![allow(clippy::module_name_repetitions)]

use clap::Parser;
use std::time::Duration;

mod config;
mod error;
mod extract;
mod load;
mod transform;

use config::Config;
use error::EtlError;

/// BionicPRO ETL (RPT-001).
#[derive(Parser, Debug)]
#[command(name = "etl", about = "BionicPRO ETL: Polars → ClickHouse")]
struct Cli {
    #[arg(long, env = "PG_URL")]
    pg_url: String,

    #[arg(long, env = "CH_URL")]
    ch_url: String,

    /// YYYY-MM-DD, Airflow передаёт через {{ ds }}
    #[arg(long, env = "ETL_DATE")]
    date: String,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,etl=debug".into()),
        )
        .init();

    if let Err(e) = run().await {
        tracing::error!(error = %e, "ETL failed");
        std::process::exit(1);
    }
}

/// Оркестрация ETL-конвейера.
async fn run() -> Result<(), EtlError> {
    let cli = Cli::parse();
    tracing::info!(date = %cli.date, "ETL started");

    let config = Config::new(cli.pg_url, cli.ch_url, cli.date)?;

    let http_client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| EtlError::Config(e.to_string()))?;

    load::verify_watermark(&http_client, &config.ch_url, &config.date).await?;

    if load::check_already_loaded(&http_client, &config.ch_url, &config.date).await? {
        tracing::info!(date = %config.date, "ETL skipped — data already loaded (А-003)");
        return Ok(());
    }

    let pg_url = config.pg_url.clone();
    let date = config.date.clone();
    let df = tokio::task::spawn_blocking(move || {
        extract::extract_telemetry(&pg_url, &date)
    })
    .await
    .map_err(|e| EtlError::Extract(format!("spawn_blocking: {e}")))??;

    if df.height() == 0 {
        tracing::warn!(date = %config.date, "no data for date, skipping load");
        return Ok(());
    }

    let rows = transform::transform(df)?;

    if rows.is_empty() {
        return Err(EtlError::Transform("produced zero rows".into()));
    }

    load::load_to_clickhouse(&http_client, &config.ch_url, &rows).await?;
    load::verify_data_quality(&http_client, &config.ch_url, &config.date).await?;

    tracing::info!(date = %config.date, "ETL completed successfully");
    Ok(())
}
