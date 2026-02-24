-- Схема БД CRM (PostgreSQL)
-- Таблицы: clients, orders, telemetry

CREATE TABLE IF NOT EXISTS public.clients (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    full_name TEXT NOT NULL,
    email TEXT,
    created_at TIMESTAMP DEFAULT now()
);

CREATE TABLE IF NOT EXISTS public.orders (
    id BIGSERIAL PRIMARY KEY,
    client_id BIGINT REFERENCES public.clients(id),
    prosthesis_id BIGINT NOT NULL,
    order_date DATE NOT NULL,
    status TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS public.telemetry (
    id BIGSERIAL PRIMARY KEY,
    prosthesis_id BIGINT NOT NULL,
    recorded_at TIMESTAMP NOT NULL,
    response_ms FLOAT,
    movements INT,
    errors INT,
    battery_pct FLOAT,
    signal_quality FLOAT
);

-- Пользователь для Debezium (CDC, Задание 4)
DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'debezium_user') THEN
        CREATE ROLE debezium_user WITH LOGIN PASSWORD 'debezium_password' REPLICATION;
    END IF;
END
$$;

GRANT SELECT ON ALL TABLES IN SCHEMA public TO debezium_user;
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT SELECT ON TABLES TO debezium_user;
GRANT CREATE ON DATABASE crm_db TO debezium_user;
ALTER TABLE public.clients OWNER TO debezium_user;
ALTER TABLE public.orders OWNER TO debezium_user;

-- Таблица профилей Яндекс ID
CREATE TABLE IF NOT EXISTS public.yandex_profiles (
    id BIGSERIAL PRIMARY KEY,
    keycloak_user_id TEXT NOT NULL UNIQUE,
    yandex_id TEXT NOT NULL,
    login TEXT,
    display_name TEXT,
    email TEXT,
    avatar_url TEXT,
    created_at TIMESTAMP DEFAULT now(),
    updated_at TIMESTAMP DEFAULT now()
);
