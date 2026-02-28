#!/usr/bin/env python3
"""BionicPRO smoke tests for the docker-compose baseline."""

from __future__ import annotations

import http.client
import json
import os
import shutil
import subprocess
import time
import unittest
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from urllib.parse import urlencode, urlparse


SCRIPT_DIR = Path(__file__).resolve().parent
PROJECT_DIR = SCRIPT_DIR.parent
COMPOSE = ["docker", "compose", "-f", str(PROJECT_DIR / "docker-compose.yaml")]


def parse_json_object(text: str) -> dict:
    text = text.strip()
    for candidate in _json_candidates(text):
        try:
            return json.loads(candidate)
        except json.JSONDecodeError:
            continue
    return {}


def _json_candidates(text: str) -> list[str]:
    if not text:
        return []
    start = text.find("{")
    end = text.rfind("}")
    if start == 0 and end == len(text) - 1:
        return [text]
    candidates = []
    if start != -1 and end >= start:
        candidates.append(text[start : end + 1])
    if text not in candidates:
        candidates.insert(0, text)
    return candidates


class SmokeTests(unittest.TestCase):
    LDAP_BIND_DN = "cn=admin,dc=example,dc=com"
    KEYCLOAK_ADMIN_PASSWORD = "admin"

    @classmethod
    def setUpClass(cls) -> None:
        missing = [dep for dep in ("python3", "docker") if shutil.which(dep) is None]
        if missing:
            raise unittest.SkipTest(f"Missing dependencies: {', '.join(missing)}")
        cls.ldap_password = os.environ.get("LDAP_ADMIN_PASSWORD", "admin")

    @classmethod
    def compose(cls, *args: str, timeout: int = 30) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [*COMPOSE, *args],
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )

    @classmethod
    def compose_exec(
        cls, service: str, *cmd: str, timeout: int = 30
    ) -> subprocess.CompletedProcess[str]:
        return cls.compose("exec", "-T", service, *cmd, timeout=timeout)

    @staticmethod
    def output(result: subprocess.CompletedProcess[str]) -> str:
        return (result.stdout + "\n" + result.stderr).strip()

    @staticmethod
    def http_request(
        url: str,
        method: str = "GET",
        headers: dict[str, str] | None = None,
        timeout: int = 5,
    ) -> tuple[int, list[tuple[str, str]], str]:
        parsed = urlparse(url)
        if parsed.scheme not in {"http", "https"} or not parsed.hostname:
            return 0, [], ""
        path = parsed.path or "/"
        if parsed.query:
            path = f"{path}?{parsed.query}"
        conn_cls = (
            http.client.HTTPSConnection
            if parsed.scheme == "https"
            else http.client.HTTPConnection
        )
        conn = conn_cls(
            parsed.hostname,
            parsed.port or (443 if parsed.scheme == "https" else 80),
            timeout=timeout,
        )
        try:
            conn.request(method, path, headers=headers or {})
            resp = conn.getresponse()
            return (
                resp.status,
                resp.getheaders(),
                resp.read().decode("utf-8", errors="replace"),
            )
        except Exception:
            return 0, [], ""
        finally:
            conn.close()

    @staticmethod
    def header_values(headers: list[tuple[str, str]], name: str) -> list[str]:
        needle = name.lower()
        return [value for key, value in headers if key.lower() == needle]

    def assert_http_status(
        self,
        url: str,
        expected: int,
        *,
        method: str = "GET",
        headers: dict[str, str] | None = None,
    ) -> None:
        status, _, _ = self.http_request(url, method=method, headers=headers)
        self.assertEqual(
            status, expected, f"{url}: expected HTTP {expected}, got HTTP {status}"
        )

    def compose_rows(self, fmt: str) -> dict[str, str]:
        result = self.compose("ps", "--format", fmt)
        self.assertEqual(
            result.returncode, 0, self.output(result) or "docker compose ps failed"
        )
        rows: dict[str, str] = {}
        for line in result.stdout.splitlines():
            parts = line.strip().split(maxsplit=1)
            if len(parts) == 2:
                rows[parts[0]] = parts[1].lower()
        return rows

    def assert_exec_contains(
        self, service: str, cmd: tuple[str, ...], needle: str
    ) -> str:
        result = self.compose_exec(service, *cmd)
        out = self.output(result)
        self.assertEqual(result.returncode, 0, out)
        self.assertIn(needle, out)
        return out

    def psql(self, *args: str) -> subprocess.CompletedProcess[str]:
        return self.compose_exec(
            "crm_db", "psql", "-U", "crm_user", "-d", "crm_db", *args
        )

    def ldap_search(
        self, base: str, flt: str, attr: str
    ) -> subprocess.CompletedProcess[str]:
        return self.compose_exec(
            "openldap",
            "ldapsearch",
            "-x",
            "-H",
            "ldap://localhost",
            "-D",
            self.LDAP_BIND_DN,
            "-w",
            self.ldap_password,
            "-b",
            base,
            flt,
            attr,
        )

    def test_01_containers_health_http_and_frontend(self) -> None:
        row_checks = [
            (
                "{{.Service}} {{.State}}",
                (
                    "keycloak_db",
                    "keycloak",
                    "crm_db",
                    "openldap",
                    "redis",
                    "auth",
                    "frontend",
                ),
                "running",
            ),
            ("{{.Service}} {{.Health}}", ("keycloak_db", "crm_db", "redis"), "healthy"),
        ]
        for fmt, services, expected in row_checks:
            rows = self.compose_rows(fmt)
            for svc in services:
                with self.subTest(format=fmt, service=svc):
                    self.assertIn(svc, rows)
                    self.assertIn(expected, rows[svc])

        for url, expected in (
            ("http://localhost:3000", 200),
            ("http://localhost:8080", 200),
            ("http://localhost:8081/healthz", 200),
            ("http://localhost:8081/login", 303),
        ):
            with self.subTest(url=url):
                self.assert_http_status(url, expected)

        status_3000, _, body_3000 = self.http_request("http://localhost:3000")
        self.assertEqual(status_3000, 200)
        self.assertIn("root", body_3000)

    def test_02_auth_cookie_cors_and_ttl(self) -> None:
        status, headers, _ = self.http_request("http://localhost:8081/login")
        cookies = " ".join(self.header_values(headers, "set-cookie")).lower()
        self.assertEqual(status, 303)
        self.assertIn("httponly", cookies)
        self.assertIn("samesite=strict", cookies)

        cors_cases = [
            (
                {
                    "Origin": "http://localhost:3000",
                    "Access-Control-Request-Method": "GET",
                },
                "localhost:3000",
                True,
            ),
            (
                {
                    "Origin": "http://evil.example.com",
                    "Access-Control-Request-Method": "GET",
                },
                "evil.example.com",
                False,
            ),
        ]
        for headers_case, needle, should_contain in cors_cases:
            _, h, _ = self.http_request(
                "http://localhost:8081/me", method="OPTIONS", headers=headers_case
            )
            allow_origin = " ".join(
                self.header_values(h, "access-control-allow-origin")
            )
            with self.subTest(origin=headers_case["Origin"]):
                if should_contain:
                    self.assertIn(needle, allow_origin)
                else:
                    self.assertNotIn(needle, allow_origin)

        self.assert_http_status("http://localhost:8081/me", 401)
        self.assert_http_status("http://localhost:8081/api/reports", 401)

        kc = self.compose_exec(
            "keycloak",
            "bash",
            "-lc",
            f"/opt/keycloak/bin/kcadm.sh config credentials --server http://localhost:8080 --realm master --user admin --password {self.KEYCLOAK_ADMIN_PASSWORD} 2>/dev/null && /opt/keycloak/bin/kcadm.sh get realms/reports-realm 2>/dev/null",
            timeout=40,
        )
        ttl = parse_json_object(kc.stdout).get("accessTokenLifespan")
        self.assertEqual(
            ttl, 120, f"Unexpected accessTokenLifespan: {ttl}, raw={kc.stdout[:200]}"
        )

    def test_03_postgres_redis_ldap(self) -> None:
        out = self.output(self.psql("-c", "\\dt public.yandex_profiles"))
        self.assertIn("yandex_profiles", out)

        rows = self.psql("-tA", "-c", "SELECT count(*) FROM public.telemetry")
        raw = rows.stdout.strip()
        try:
            telemetry_count = int(raw)
        except ValueError:
            self.fail(f"telemetry count is not an integer: {raw!r}")
        self.assertGreater(
            telemetry_count, 0, f"telemetry count={telemetry_count}, raw={raw!r}"
        )

        self.assert_exec_contains("redis", ("redis-cli", "ping"), "PONG")

        ldap_checks = [
            ("ou=People,dc=example,dc=com", "(uid=john.doe)", "uid", "john.doe"),
            (
                "ou=Groups,dc=example,dc=com",
                "(cn=prothetic_user)",
                "cn",
                "prothetic_user",
            ),
        ]
        for base, flt, attr, needle in ldap_checks:
            result = self.ldap_search(base, flt, attr)
            self.assertEqual(result.returncode, 0, self.output(result))
            self.assertIn(needle, self.output(result))

    def test_04_airflow_health(self) -> None:
        status, _, body = self.http_request(
            "http://localhost:8082/api/v2/monitor/health"
        )
        if status == 0:
            self.skipTest(
                "Airflow is not running; start it with 'make up-airflow' to enable this check"
            )

        self.assertEqual(
            status, 200, f"Airflow /health returned HTTP {status}, body={body[:200]!r}"
        )
        payload = parse_json_object(body)
        for key in ("metadatabase", "scheduler"):
            if isinstance(payload.get(key), dict):
                self.assertEqual(
                    payload[key].get("status"),
                    "healthy",
                    f"Airflow {key} health: {payload[key]}",
                )

    def test_05_kafka_connect(self) -> None:
        status, _, body = self.http_request("http://localhost:8083/connectors")
        if status == 0:
            self.skipTest(
                "Kafka contour is not running; start it with 'make up-kafka' to enable this check"
            )
        self.assertEqual(
            status,
            200,
            f"Kafka Connect /connectors returned HTTP {status}, body={body[:200]!r}",
        )

        connector_status, _, connector_body = self.http_request(
            "http://localhost:8083/connectors/crm-postgres-connector/status"
        )
        self.assertEqual(
            connector_status,
            200,
            "Connector crm-postgres-connector is missing or unavailable. "
            "Expected HTTP 200 from /status after 'make up-kafka'.",
        )

        payload = parse_json_object(connector_body)

        connector_state = payload.get("connector", {}).get("state")
        task_state = (payload.get("tasks") or [{}])[0].get("state")
        self.assertEqual(
            connector_state,
            "RUNNING",
            f"Connector state: {connector_state}, payload={payload}",
        )
        self.assertEqual(
            task_state,
            "RUNNING",
            f"Connector task state: {task_state}, payload={payload}",
        )

    def test_06_minio(self) -> None:
        self.assert_http_status("http://localhost:9010/minio/health/live", 200)
        alias_set = self.compose_exec(
            "minio",
            "mc",
            "alias",
            "set",
            "local",
            "http://localhost:9000",
            "minioadmin",
            "minioadmin",
        )
        bucket_ls = self.compose_exec("minio", "mc", "ls", "local/reports-bucket")
        if alias_set.returncode != 0 or bucket_ls.returncode != 0:
            status, _, _ = self.http_request("http://localhost:9010/reports-bucket/")
            self.assertIn(status, {200, 403}, f"reports-bucket check status={status}")

        direct_status, _, _ = self.http_request(
            "http://localhost:9010/reports-bucket/reports/test/nonexistent.json"
        )
        self.assertIn(
            direct_status, {403, 404}, f"direct object access status={direct_status}"
        )

    def test_07_nginx_cdn_and_rate_limit(self) -> None:
        self.assert_http_status("http://localhost:80/", 404)
        status, headers, _ = self.http_request(
            "http://localhost:80/reports/test.json",
            headers={"Host": "cdn.bionicpro.local"},
        )
        self.assertGreater(status, 0)
        self.assertTrue(
            self.header_values(headers, "x-cache-status"),
            "X-Cache-Status header missing",
        )

        def one_request(_: int) -> int:
            code, _, _ = self.http_request(
                "http://localhost:80/reports/rate-limit-check.json",
                headers={"Host": "cdn.bionicpro.local"},
                timeout=3,
            )
            return code

        observed: Counter[int] = Counter()
        for total, workers in ((80, 40), (120, 60), (160, 80)):
            with ThreadPoolExecutor(max_workers=workers) as pool:
                observed.update(pool.map(one_request, range(total)))
            if observed.get(429, 0) > 0:
                break
            time.sleep(0.2)
        self.assertGreater(
            observed.get(429, 0), 0, f"rate limiter not triggered: {dict(observed)}"
        )

    def test_08_clickhouse(self) -> None:
        self.assert_http_status("http://localhost:8123/ping", 200)
        ch_query = urlencode(
            {
                "query": "SELECT name FROM system.tables WHERE database='default' AND name='report_data_mart' FORMAT TabSeparated"
            }
        )
        status, _, body = self.http_request(f"http://localhost:8123/?{ch_query}")
        self.assertEqual(status, 200)
        self.assertIn("report_data_mart", body)

    def test_09_etl(self) -> None:
        pg_url = "postgresql://crm_user:crm_password@crm_db:5432/crm_db"
        ch_url = "http://clickhouse:8123/"
        network = "architecture-bionicpro_default"
        image = "architecture-bionicpro-etl:latest"

        result = subprocess.run(
            [
                "docker",
                "run",
                "--rm",
                "--network",
                network,
                "-e",
                f"PG_URL={pg_url}",
                "-e",
                f"CH_URL={ch_url}",
                image,
                "--pg-url",
                pg_url,
                "--ch-url",
                ch_url,
                "--date",
                time.strftime("%Y-%m-%d"),
            ],
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )
        out = self.output(result)
        self.assertEqual(
            result.returncode,
            0,
            f"ETL container failed with exit code {result.returncode}. Output:\n{out[:500]}",
        )
        self.assertIn("ETL", out)

    def test_10_cdc(self) -> None:
        import random
        import uuid
        import json

        unique_name = f"cdc_smoke_test_{uuid.uuid4().hex[:8]}"
        user_id = random.randint(10000, 99999)
        prosthesis_id = random.randint(1000, 9999)
        today = time.strftime("%Y-%m-%d")

        # --- STEP 1: Postgres Insert ---
        insert_client_res = self.psql(
            "-t",
            "-c",
            f"INSERT INTO public.clients (user_id, full_name, email) VALUES ({user_id}, '{unique_name}', '{unique_name}@example.com') RETURNING id;",
        )
        self.assertEqual(
            insert_client_res.returncode,
            0,
            f"Failed Postgres clients INSERT: {self.output(insert_client_res)}",
        )
        try:
            out_str = self.output(insert_client_res).strip()
            client_id_str = next(
                line.strip() for line in out_str.split("\n") if line.strip().isdigit()
            )
            client_id = int(client_id_str)
        except (ValueError, StopIteration):
            self.fail(
                f"Could not parse Postgres client ID: '{self.output(insert_client_res)}'"
            )

        insert_order_res = self.psql(
            "-c",
            f"INSERT INTO public.orders (client_id, prosthesis_id, order_date, status) VALUES ({client_id}, {prosthesis_id}, '{today}', 'completed');",
        )
        self.assertEqual(
            insert_order_res.returncode,
            0,
            f"Failed Postgres orders INSERT: {self.output(insert_order_res)}",
        )

        # --- STEP 2: Kafka / Debezium Capture ---
        kafka_found = False
        for _ in range(5):
            time.sleep(5)
            kafka_res = subprocess.run(
                [
                    "docker",
                    "compose",
                    "-f",
                    "docker-compose.kafka.yaml",
                    "exec",
                    "kafka",
                    "kafka-console-consumer",
                    "--bootstrap-server",
                    "localhost:9092",
                    "--topic",
                    "crm.public.clients",
                    "--from-beginning",
                    "--timeout-ms",
                    "5000",
                ],
                capture_output=True,
                text=True,
            )
            if unique_name in kafka_res.stdout:
                kafka_found = True
                break

        self.assertTrue(
            kafka_found,
            f"Step 2 failed. Record '{unique_name}' not found in Kafka topic crm.public.clients! This means Debezium did not capture/send the Postgres event.",
        )

        # --- STEP 3: ClickHouse Materialized View ---
        ch_found = False
        ch_query = urlencode(
            {
                "query": f"SELECT count() FROM default.cdc_report_data_mart WHERE crm_client_name = '{unique_name}' FORMAT TabSeparated"
            }
        )
        for i in range(5):
            time.sleep(3)
            status, _, body = self.http_request(f"http://localhost:8123/?{ch_query}")
            if status == 200 and int(body.strip()) > 0:
                ch_found = True
                break

        if not ch_found:
            debug_query = urlencode(
                {
                    "query": "SELECT * FROM default.cdc_report_data_mart ORDER BY cdc_ingested_at DESC LIMIT 5 FORMAT JSONEachRow"
                }
            )
            _, _, debug_body = self.http_request(
                f"http://localhost:8123/?{debug_query}"
            )
            self.fail(
                f"Step 3 failed. Record '{unique_name}' successfully reached Kafka, but ClickHouse Materialized View didn't ingest it.\nRecent CH records:\n{debug_body}"
            )

        self.assertTrue(ch_found)


def main() -> int:
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(SmokeTests)
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
