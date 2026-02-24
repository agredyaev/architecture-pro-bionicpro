"""
BionicPRO ETL Reports DAG (RPT-001).
Оркестрация: Polars → ClickHouse (Rust CLI).
"""

import os
from datetime import datetime, timedelta

from airflow import DAG
from airflow.providers.docker.operators.docker import DockerOperator

ETL_IMAGE = os.getenv("ETL_IMAGE", "architecture-bionicpro-etl:latest")
DOCKER_NETWORK = os.getenv("AIRFLOW_DOCKER_NETWORK", "architecture-bionicpro_default")
PG_URL = os.getenv("PG_URL")
CH_URL = os.getenv("CH_URL")

if not PG_URL or not CH_URL:
    raise RuntimeError("PG_URL and CH_URL must be set for bionicpro_etl_reports DAG")

default_args = {
    "owner": "bionicpro",
    "retries": 2,
    "retry_delay": timedelta(minutes=5),
}

with DAG(
    "bionicpro_etl_reports",
    default_args=default_args,
    schedule="@daily",
    start_date=datetime(2026, 1, 1),
    catchup=False,
    tags=["bionicpro", "etl", "reports"],
) as dag:
    etl_task = DockerOperator(
        task_id="run_rust_etl",
        image=ETL_IMAGE,
        api_version="auto",
        docker_url="unix://var/run/docker.sock",
        network_mode=DOCKER_NETWORK,
        mount_tmp_dir=False,
        auto_remove="success",
        command=[
            "--pg-url",
            PG_URL,
            "--ch-url",
            CH_URL,
            "--date",
            '{{ ds if ds is defined else macros.datetime.utcnow().strftime("%Y-%m-%d") }}',
        ],
    )
