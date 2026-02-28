SHELL := /bin/bash
.DEFAULT_GOAL := help

COMPOSE := docker compose
COMPOSE_BASE := -f docker-compose.yaml
COMPOSE_AIRFLOW := -f docker-compose.airflow.yaml
COMPOSE_KAFKA := -f docker-compose.kafka.yaml
COMPOSE_ALL := $(COMPOSE_BASE) $(COMPOSE_AIRFLOW) $(COMPOSE_KAFKA)
COMPOSE_PROJECT ?= architecture-bionicpro
PROJECT_NETWORK ?= $(COMPOSE_PROJECT)_default
PLANTUML_JAR ?= $(firstword $(wildcard plantuml-*.jar .tmp/plantuml-*.jar))
PYTHON_BIN := $(shell command -v python3 2>/dev/null || command -v python 2>/dev/null)

.PHONY: help env env-gen up-core down-core up-task1 down-task1 up-task2 down-task2 \
  up-task3 down-task3 up-airflow down-airflow up-kafka down-kafka \
  up-all down-all ps logs config-check check-plantuml diagrams-svg clean \
  check-python test-unit test-smoke test-all build-etl-image lint audit

## @@ Общие / Common
help: ## Показать доступные цели
	@awk 'BEGIN {FS=":.*## "} \
		/^## @@/ {printf "\n\033[1m%s\033[0m\n", substr($$0,7)} \
		/^[a-zA-Z0-9_.-]+:.*## / {printf "  \033[36m%-22s\033[0m %s\n", $$1, $$2}' $(MAKEFILE_LIST)

## @@ Подготовка окружения / Environment preparation
env: ## Создать .env из .env.example + сгенерировать env/*.env
	@if [ -f .env ]; then \
		echo "Файл .env уже существует. Перезаписать? [y/N]"; \
		read ans; \
		[ "$$ans" = "y" ] || { echo "Отменено."; exit 0; }; \
	fi
	cp .env.example .env
	@$(MAKE) --no-print-directory env-gen
	@echo ".env создан из .env.example; env/*.env сгенерированы."

env-gen: ## Сгенерировать env/*.env из .env (вызывается автоматически)
	@mkdir -p env
	@set -a && . ./.env && set +a && \
	grep -E '^[A-Z_]+_DB_NAME=' .env | while IFS='=' read -r key value; do \
		prefix="$${key%_DB_NAME}"; \
		uvar="$${prefix}_DB_USER"; pvar="$${prefix}_DB_PASSWORD"; \
		printf "POSTGRES_DB=%s\nPOSTGRES_USER=%s\nPOSTGRES_PASSWORD=%s\n" \
			"$$value" "$${!uvar}" "$${!pvar}" > "env/$${value}.env"; \
	done; \
	if [ -n "$$KC_DB_URL" ]; then \
		host=$$(echo "$$KC_DB_URL" | sed -E 's|.*://([^:/]+).*|\1|'); \
		found=$$(grep -m1 "_DB_NAME=$$host$$" .env); \
		if [ -n "$$found" ]; then \
			p="$${found%%_DB_NAME=*}"; \
			uv="$${p}_DB_USER"; pv="$${p}_DB_PASSWORD"; \
			printf "KC_DB_USERNAME=%s\nKC_DB_PASSWORD=%s\n" \
				"$${!uv}" "$${!pv}" > env/keycloak.env; \
		fi; \
	fi

## @@ Контуры (запуск/остановка) / Contours (start/stop)
up-task1: ## Задание 1 (Безопасность): Keycloak, LDAP, Redis, BFF, Frontend
	$(COMPOSE) $(COMPOSE_BASE) --profile task1 up -d

down-task1: ## Остановить задание 1
	$(COMPOSE) $(COMPOSE_BASE) --profile task1 down

up-task2: ## Задание 2 (Отчёты): task1 + ClickHouse
	$(COMPOSE) $(COMPOSE_BASE) --profile task2 up -d

down-task2: ## Остановить задание 2
	$(COMPOSE) $(COMPOSE_BASE) --profile task2 down

up-task3: ## Задание 3 (Кеширование): task2 + Minio, Nginx CDN
	$(COMPOSE) $(COMPOSE_BASE) --profile task3 up -d

down-task3: ## Остановить задание 3
	$(COMPOSE) $(COMPOSE_BASE) --profile task3 down

up-core: ## Запустить базовый контур (все задания 1-3)
	$(COMPOSE) $(COMPOSE_BASE) --profile task3 up -d

down-core: ## Остановить базовый контур
	$(COMPOSE) $(COMPOSE_BASE) --profile task1 --profile task2 --profile task3 down

up-airflow: ## Запустить Airflow
	$(MAKE) --no-print-directory build-etl-image
	$(COMPOSE) $(COMPOSE_AIRFLOW) up -d

down-airflow: ## Остановить Airflow
	$(COMPOSE) $(COMPOSE_AIRFLOW) down

airflow-password: ## Получить сгенерированный пароль администратора Airflow
	@echo "Извлечение пароля из логов Airflow..."
	@$(COMPOSE) $(COMPOSE_AIRFLOW) logs airflow-webserver | grep -i "password for user 'admin'" | tail -n 1 | awk -F': ' '{print $$2}' || echo "Пароль не найден."

build-etl-image: ## Собрать ETL образ для запуска через Airflow DockerOperator
	docker build -t architecture-bionicpro-etl:latest -f etl/Dockerfile etl

up-kafka: ## Запустить Kafka + Debezium
	$(COMPOSE) $(COMPOSE_KAFKA) up -d
	@echo "Ожидание запуска kafka-connect (до 120 секунд)..."
	@for i in {1..24}; do \
		if curl -s -f -o /dev/null "http://localhost:8083/"; then \
			echo "kafka-connect API доступен."; \
			break; \
		fi; \
		echo "Ожидание kafka-connect ($$i/24)..."; \
		sleep 5; \
	done
	@set -euo pipefail; \
	set -a && . ./.env && set +a; \
	CONNECTOR_NAME=crm-postgres-connector; \
	if curl -fsS "http://localhost:8083/connectors/$$CONNECTOR_NAME/status" >/dev/null 2>&1; then \
		echo "Коннектор $$CONNECTOR_NAME уже существует, повторная регистрация не требуется."; \
	else \
		echo "Регистрация коннектора $$CONNECTOR_NAME..."; \
		sed "s/__DEBEZIUM_PASSWORD__/$$DEBEZIUM_PASSWORD/g" debezium/connector-config.json \
			| curl -sS -X POST http://localhost:8083/connectors \
				-H "Content-Type: application/json" \
				-d @- | jq .; \
	fi

down-kafka: ## Остановить Kafka + Debezium
	$(COMPOSE) $(COMPOSE_KAFKA) down

## @@ Сводные цели / All contours
up-all: up-core up-airflow up-kafka build-etl-image ## Запустить все контуры

PROFILE_ALL := --profile task1 --profile task2 --profile task3

down-all: ## Остановить все контуры
	$(COMPOSE) $(COMPOSE_ALL) $(PROFILE_ALL) down

## @@ Диагностика / Diagnosis
ps: ## Статус контейнеров
	$(COMPOSE) $(COMPOSE_ALL) $(PROFILE_ALL) ps

logs: ## Журналы (SERVICE=<имя>)
	$(COMPOSE) $(COMPOSE_ALL) $(PROFILE_ALL) logs -f --tail=50 $(SERVICE)

config-check: ## Проверка конфигурации compose-файлов
	$(COMPOSE) $(COMPOSE_BASE) $(PROFILE_ALL) config -q
	$(COMPOSE) $(COMPOSE_AIRFLOW) config -q
	$(COMPOSE) $(COMPOSE_KAFKA) config -q
	@echo "Все конфигурации корректны."

## @@ Диаграммы / Diagrams
check-plantuml: ## Проверка наличия PlantUML JAR
	@if [ -z "$(PLANTUML_JAR)" ]; then \
		echo "ОШИБКА: не найден файл plantuml-*.jar"; \
		echo "Скачайте PlantUML, например:"; \
		echo "  curl -L -o plantuml-1.2026.1.jar https://github.com/plantuml/plantuml/releases/download/v1.2026.1/plantuml-1.2026.1.jar"; \
		exit 1; \
	fi

diagrams-svg: check-plantuml ## Рендер PlantUML → SVG
	@set -euo pipefail; \
	mkdir -p docs/diagrams/img; \
	for f in docs/diagrams/*.puml; do \
		grep -q 'smetana' "$$f" || { echo "ОШИБКА: $$f не содержит smetana"; exit 1; }; \
		echo "Рендер $$f..."; \
		java -jar $(PLANTUML_JAR) -tsvg -o img "$$f"; \
	done

## @@ Тесты / Tests
check-python: ## Проверка интерпретатора Python (python3/python)
	@if [ -n "$(PYTHON_BIN)" ]; then \
		echo "Python найден: $(PYTHON_BIN)"; \
	else \
		echo "ОШИБКА: Python не найден (ни python3, ни python)."; \
		echo "Установите Python 3 и повторите: make test-smoke"; \
		exit 1; \
	fi

test-unit: ## Модульные + интеграционные тесты (cargo test в Docker)
	@mkdir -p auth/tests/fixtures
	@cp keycloak/realm-export.json auth/tests/fixtures/realm-export.json
	@cp clickhouse/init/01_report_data_mart.sql auth/tests/fixtures/01_report_data_mart.sql
	@cp clickhouse/init/02_cdc_tables.sql auth/tests/fixtures/02_cdc_tables.sql
	@cp airflow/dags/etl_reports.py auth/tests/fixtures/etl_reports.py
	@cp nginx/nginx.conf auth/tests/fixtures/nginx.conf
	@cp docker-compose.yaml auth/tests/fixtures/docker-compose.yaml
	@cp .env.example auth/tests/fixtures/env.example
	docker build --target test -t auth-test -f auth/Dockerfile auth/ \
		|| { rm -rf auth/tests/fixtures; exit 1; }
	@rm -rf auth/tests/fixtures
	@echo "Все модульные и интеграционные тесты пройдены."

test-smoke: check-python ## Smoke-тест docker-compose (требует запущенный make up-core)
	@$(PYTHON_BIN) scripts/smoke_test.py

test-all: test-unit test-smoke ## Запуск всех тестов

## @@ Качество кода / Code Quality
lint: ## Проверка clippy (auth + etl)
	cargo clippy --manifest-path auth/Cargo.toml -- -D warnings
	cargo clippy --manifest-path etl/Cargo.toml  -- -D warnings

audit: ## Проверка зависимостей на CVE (auth + etl)
	cargo audit --manifest-path auth/Cargo.toml
	cargo audit --manifest-path etl/Cargo.toml

## @@ Очистка / Cleanup
clean: ## Полная очистка проекта (контейнеры, образы, тома, сети)
	@set -euo pipefail; \
	echo "==> [1/3] Удаление контейнеров/образов/томов compose"; \
	$(COMPOSE) $(COMPOSE_ALL) $(PROFILE_ALL) down -v --remove-orphans --rmi all; \
	echo "==> [2/3] Удаление сетей проекта (если есть)"; \
	nets=$$(docker network ls -q --filter label=com.docker.compose.project=$(COMPOSE_PROJECT)); \
	if [ -n "$$nets" ]; then docker network rm $$nets >/dev/null 2>&1 || true; fi; \
	docker network rm $(PROJECT_NETWORK) >/dev/null 2>&1 || true; \
	echo "==> [3/3] Удаление томов проекта (если есть)"; \
	vols=$$(docker volume ls -q --filter label=com.docker.compose.project=$(COMPOSE_PROJECT)); \
	if [ -n "$$vols" ]; then docker volume rm $$vols >/dev/null 2>&1 || true; fi; \
	echo "Очистка завершена."
