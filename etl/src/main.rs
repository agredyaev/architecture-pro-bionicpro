#![deny(clippy::all, clippy::pedantic)]
#![allow(clippy::module_name_repetitions)]

use clap::Parser;
use std::time::{Duration, Instant};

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

#[cfg(feature = "heap-profile")]
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

#[tokio::main]
async fn main() {
    #[cfg(feature = "heap-profile")]
    let _profiler = dhat::Profiler::new_heap();

    // -- Start CPU Profiler --
    #[cfg(feature = "cpu-profile")]
    let pprof_guard = pprof::ProfilerGuardBuilder::default()
        .frequency(100)
        .blocklist(&["libc", "libgcc", "pthread", "vdso"])
        .build()
        .unwrap();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,etl=debug".into()),
        )
        .init();

    if let Err(e) = run().await {
        tracing::error!(error = %e, "ETL failed");
    }

    // Save flamegraph on exit
    #[cfg(feature = "cpu-profile")]
    if let Ok(report) = pprof_guard.report().build() {
        let mut file = std::fs::File::create("flamegraph-cpu.svg").unwrap();
        report.flamegraph(&mut file).unwrap();
        tracing::info!("CPU Flamegraph saved to flamegraph-cpu.svg");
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

    // ETL-001: прямой await — устранён spawn_blocking и двойной tokio runtime.
    let t_extract = Instant::now();
    let df = extract::extract_telemetry(&config.pg_url, &config.date).await?;
    tracing::info!(
        rows = df.height(),
        date = %config.date,
        duration_ms = t_extract.elapsed().as_millis(),
        phase = "extract",
        "phase completed"
    );

    if df.height() == 0 {
        tracing::warn!(date = %config.date, "no data for date, skipping load");
        return Ok(());
    }

    let t_transform = Instant::now();
    let rows = transform::transform(df)?;
    tracing::info!(
        rows = rows.len(),
        duration_ms = t_transform.elapsed().as_millis(),
        phase = "transform",
        "phase completed"
    );

    if rows.is_empty() {
        return Err(EtlError::Transform("produced zero rows".into()));
    }

    let t_load = Instant::now();
    load::load_to_clickhouse(&http_client, &config.ch_url, &rows).await?;
    tracing::info!(
        rows = rows.len(),
        duration_ms = t_load.elapsed().as_millis(),
        phase = "load",
        "phase completed"
    );
    load::verify_data_quality(&http_client, &config.ch_url, &config.date).await?;

    tracing::info!(date = %config.date, "ETL completed successfully");
    Ok(())
}
