# BionicPRO Architecture Platform

Implementation-focused reference system for secure authentication, reporting, caching, and CDC data processing.

![Rust](https://img.shields.io/badge/Rust-Axum-000000?logo=rust&logoColor=white)
![React](https://img.shields.io/badge/React-18-61DAFB?logo=react&logoColor=white)
![TypeScript](https://img.shields.io/badge/TypeScript-4.9-3178C6?logo=typescript&logoColor=white)
![Keycloak](https://img.shields.io/badge/Keycloak-21.1-4D4D4D?logo=keycloak&logoColor=white)
![OpenLDAP](https://img.shields.io/badge/OpenLDAP-1.5.0-2D8C3C?logo=openldap&logoColor=white)
![PostgreSQL](https://img.shields.io/badge/PostgreSQL-14-4169E1?logo=postgresql&logoColor=white)
![ClickHouse](https://img.shields.io/badge/ClickHouse-23.8-FFCC01?logo=clickhouse&logoColor=black)
![Kafka](https://img.shields.io/badge/Kafka-7.5.3-231F20?logo=apachekafka&logoColor=white)
![Debezium](https://img.shields.io/badge/Debezium-2.5-1B4B8A?logo=debezium&logoColor=white)
![Airflow](https://img.shields.io/badge/Airflow-3.1.7-017CEE?logo=apacheairflow&logoColor=white)
![MinIO](https://img.shields.io/badge/MinIO-S3%20Cache-C72E49?logo=minio&logoColor=white)
![Nginx](https://img.shields.io/badge/Nginx-CDN%20Proxy-009639?logo=nginx&logoColor=white)
![Docker Compose](https://img.shields.io/badge/Docker-Compose-2496ED?logo=docker&logoColor=white)

## Core capabilities

- SSO and access control with Keycloak, OpenLDAP, PKCE, and MFA.
- Reporting pipeline: ETL to ClickHouse with batch and CDC flows.
- Cached report delivery via S3-compatible storage and Nginx reverse proxy.
- Infrastructure orchestration with Docker Compose and Airflow.

## Documentation

### Specifications

- [Security Specification](docs/specifications/task1_security_spec.md)
- [Reports Specification](docs/specifications/task2_reports_spec.md)
- [Caching Specification](docs/specifications/task3_caching_spec.md)
- [CDC Specification](docs/specifications/task4_cdc_spec.md)

### Requirements and validation

- [Requirements Registry](docs/requirements/requirements_registry.csv)
- [Traceability Matrix](docs/requirements/traceability_matrix.md)
- [Verification Matrix](docs/requirements/verification_matrix.md)


### Diagram preview

![C4 Baseline Diagram](docs/diagrams/img/c4_baseline.svg)
![C4 Security Diagram](docs/diagrams/img/c4_security.svg)
![C4 Reports Diagram](docs/diagrams/img/c4_reports.svg)
![C4 Full Diagram](docs/diagrams/img/c4_full.svg)

## Architecture diagrams

- [C4 Baseline (SVG)](docs/diagrams/img/c4_baseline.svg) | [PlantUML source](docs/diagrams/c4_baseline.puml)
- [C4 Security (SVG)](docs/diagrams/img/c4_security.svg) | [PlantUML source](docs/diagrams/c4_security.puml)
- [C4 Reports (SVG)](docs/diagrams/img/c4_reports.svg) | [PlantUML source](docs/diagrams/c4_reports.puml)
- [C4 Full (SVG)](docs/diagrams/img/c4_full.svg) | [PlantUML source](docs/diagrams/c4_full.puml)


## Quick start

### Prerequisites

- Docker + Docker Compose
- Python 3 (for smoke tests)
- Java (for PlantUML rendering)

### Run the platform

```bash
# 1) Create .env and generate service env files
make env

# Optional for local report links without custom DNS
# (instead of mapping cdn.bionicpro.local in /etc/hosts)
echo "CDN_BASE_URL=http://localhost" >> .env

# 2) Start all profiles (task1 + task2 + task3, Airflow, Kafka)
make up-all

# 3) Check running services
make ps

# 4) Run smoke checks
make test-smoke

# 5) Stop everything
make down-all
```

### Start by scope (optional)

```bash
make up-task1     # security baseline
make up-task2     # task1 + clickhouse reports
make up-task3     # task2 + minio + nginx cache
make up-airflow   # etl scheduler
make up-kafka     # kafka + debezium
```

### Render diagrams

```bash
make diagrams-svg
```

If PlantUML JAR is missing, `make diagrams-svg` prints an exact download command.

## Service endpoints

- Frontend: http://localhost:3000
- API Gateway (auth): http://localhost:8081
- Keycloak: http://localhost:8080
- Airflow UI: http://localhost:8082
- Kafka Connect: http://localhost:8083
- Nginx CDN: http://localhost

If you keep `CDN_BASE_URL=https://cdn.bionicpro.local`, map it to `127.0.0.1` in your hosts file.

## Useful Make targets

```bash
make help
make up-all
make test-smoke
make clean
```
