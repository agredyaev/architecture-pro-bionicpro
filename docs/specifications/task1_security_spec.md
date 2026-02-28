# BionicPRO — Спецификация реализации: Задание 1 (Безопасность)

> Версия: 1.0 | Дата: 2026-02-23

---

## 1. Цель и границы задания

Задание 1 устраняет уязвимость SSO (Code Grant без PKCE, маркеры на клиентской стороне) и внедряет контур безопасности BFF с серверным хранением маркеров.

**Границы:**
- Сервис `auth` (BFF): PKCE, сессии, шифрование маркеров, ротация сессий, проксирование.
- Keycloak: LDAP Federation, MFA (OTP), Identity Brokering (Яндекс ID).
- Миграция клиентской части на cookie-авторизацию.
- C4-диаграммы: `c4_baseline.puml`, `c4_security.puml`.

**Вне границ:** ETL, Airflow, ClickHouse, Kafka, Debezium, Minio, Nginx CDN.

---

## 2. Перечень требований

Требования SEC-001..SEC-013 определены в реестре: `docs/requirements/requirements_registry.csv`.
Трассируемость: `docs/requirements/traceability_matrix.md`.
Верификация: `docs/requirements/verification_matrix.md`.

---

## 3. Архитектурные решения

### 3.1. BFF-паттерн (Backend For Frontend)

Клиентская часть (React SPA) не взаимодействует с Keycloak напрямую. Все операции авторизации проходят через `auth`:
1. Клиент → `GET /login` → BFF генерирует PKCE, сохраняет `code_verifier` + `state` в сессию → HTTP 302 на Keycloak.
2. Keycloak → `GET /callback?code=...&state=...` → BFF проверяет `state`, обменивает код + `code_verifier` + `client_secret` на маркеры → шифрует refresh_token (AES-256-GCM) → сохраняет в Redis → `Set-Cookie` → HTTP 302.
3. Клиент → `GET /api/reports` (с cookie) → `session_guard` проверяет сессию и роль (однократное чтение `SessionData` из Redis через `request.extensions`) → `token_refresh` при истечении выполняет refresh (`access_token_expires_at` проверяется без JWT decode) и, если `ROTATE_SESSION_EACH_REQUEST=true`, выполняет ротацию session_id.
4. Клиент → `GET/POST /api/{*path}` (с cookie) → те же промежуточные слои (`session_guard` + `token_refresh`) → прокси к API (streaming body без буферизации через `wrap_stream`/`bytes_stream`).

### 3.2. Слои DDD

| Слой | Каталог | Ответственность |
|---|---|---|
| Предметная область | `models/` | `SessionData`, `OAuthState`, `YandexProfile` |
| Прикладные сценарии | `services/` | `session.rs` (управление сессией), `token.rs` (шифрование, проверка JWT), `health.rs` (проверка БД) |
| Инфраструктурные адаптеры | `db/` | `users.rs` (upsert профиля Яндекс ID в PostgreSQL) |
| Внешние интерфейсы | `routes/`, `middleware/` | HTTP-обработчики, промежуточные слои |

### 3.3. Принцип DI

Общее состояние (`AppState`) содержит:
- `config: Arc<Config>` — конфигурация из переменных окружения.
- `oauth_client: BasicClient` — OAuth 2.0 клиент (PKCE).
- `http_client: reqwest::Client` — HTTP-клиент для Keycloak API.
- `db_pool: sqlx::PgPool` — пул подключений к PostgreSQL.
- `health_cache: HealthCache` — кешированный результат проверки PostgreSQL (TTL 5 с).
- `cors_config: CorsConfig` — разрешённый CORS-origin из `FRONTEND_URL`.

Передаётся через `State<Arc<AppState>>` в каждый обработчик.

Конфигурационные параметры:
- `ROTATE_SESSION_EACH_REQUEST` (по умолчанию `false`) — управляет ротацией session_id при каждом запросе к защищённому ресурсу. При значении `false` ротация выполняется только при входе. Значение `false` рекомендовано OWASP и снижает нагрузку на Redis.
- `REPORT_CACHE_TTL_SECS` (по умолчанию 3600) — TTL кеша отчётов на стороне BFF (не используется в текущей реализации; зарезервирован для будущей оптимизации).

---

## 4. Контракты интерфейсов

### 4.1. HTTP-маршруты auth

| Метод | Путь | Описание | Защита |
|---|---|---|---|
| GET | `/healthz` | Проверка работоспособности (PostgreSQL) | Нет |
| GET | `/login` | Редирект в Keycloak (PKCE) | Нет |
| GET | `/callback` | Обмен кода на маркеры | Нет (проверка `state`) |
| POST | `/logout` | Инвалидация сессии | Сессия |
| GET | `/me` | Информация о пользователе | Сессия + session_guard |
| GET | `/api/reports` | Получение URL отчёта (S3/CDN) | Сессия + session_guard + token_refresh |
| GET/POST | `/api/{*path}` | Проксирование к API | Сессия + session_guard + token_refresh |

### 4.2. Формат ответа GET /me

```json
{
  "user_id": "string",
  "username": "string",
  "email": "string | null",
  "roles": ["string"]
}
```

### 4.3. Cookie

| Свойство | Значение |
|---|---|
| Имя | `bionicpro_session` |
| HttpOnly | `true` |
| Secure | `true` (production); `false` (dev) |
| SameSite | `Strict` |
| Max-Age | 1800 (30 минут, скользящее окно) |

### 4.4. Политика CORS

| Свойство | Значение |
|---|---|
| `Access-Control-Allow-Origin` | `http://localhost:3000` |
| `Access-Control-Allow-Credentials` | `true` |
| `Access-Control-Allow-Methods` | `GET, POST, OPTIONS` |
| `Access-Control-Allow-Headers` | `Content-Type, X-CSRF-Token` |

---

## 5. Риски и меры снижения

| # | Риск | Мера снижения |
|---|---|---|
| 1 | Сложность настройки Keycloak (LDAP + MFA + Яндекс ID) | Пошаговая конфигурация + экспорт realm после каждого шага |
| 2 | Утечка маркеров при неверной конфигурации cookie | Тест: инспекция ответов BFF на отсутствие маркеров |
| 3 | Session Fixation | Ротация session_id при входе (обязательно); при каждом запросе к защищённому ресурсу — опционально (`ROTATE_SESSION_EACH_REQUEST`, по умолчанию `false`) |
| 4 | CSRF-атака | Двойная отправка маркера: cookie + заголовок `X-CSRF-Token` для запросов, изменяющих состояние |
| 5 | Компрометация refresh_token в Redis | Шифрование AES-256-GCM; ключ из переменной окружения `ENCRYPTION_KEY` |

---

## 6. План тестирования

### 6.1. Модульные тесты

| Тест | Файл |
|---|---|
| Шифрование/расшифровка refresh_token | `services/token.rs` (существующие тесты) |
| Проверка истечения JWT (exp) | `services/token.rs` |
| Извлечение claims из JWT | `services/token.rs` |

### 6.2. Интеграционные тесты

| ID | Сценарий |
|---|---|
| TC-SEC-001 | `GET /login` → запрос к Keycloak содержит `code_challenge` и `code_challenge_method=S256` |
| TC-SEC-002 | `GET /callback` → заголовок `Set-Cookie` содержит `HttpOnly`, `SameSite=Strict` |
| TC-SEC-003 | Ответы `/me`, `/api/*` не содержат полей `access_token`, `refresh_token` |
| TC-SEC-006 | При `ROTATE_SESSION_EACH_REQUEST=true`: два запроса к `/me` → cookie `bionicpro_session` различаются |
| TC-SEC-008 | Вход `john.doe` (LDAP) → HTTP 200; вход `jane.smith` → `/api/reports` → HTTP 403 |
| TC-SEC-012 | Пользователь с ролью `user` → GET `/api/reports` → HTTP 403 |

### 6.3. Тесты безопасности

| Сценарий | Ожидаемый результат |
|---|---|
| Маркеры в `localStorage`/`sessionStorage` | Отсутствуют |
| POST без `X-CSRF-Token` | HTTP 403 |
| Подмена `state` в callback | HTTP 400 |
| Просроченный access_token → запрос к `/me` | HTTP 200 (автообновление) |

---

## 7. Критерии приёмки

| # | Критерий |
|---|---|
| 1 | Все требования SEC-001..SEC-013 реализованы и верифицированы |
| 2 | Модульные и интеграционные тесты пройдены |
| 3 | C4-диаграммы (`c4_baseline.puml`, `c4_security.puml`) актуальны, содержат иконки из `yandex_icons.puml` |
| 4 | `docker-compose.yaml` соответствует протоколу (healthcheck, depends_on, restart, logging, DRY-якоря) |
| 5 | Dockerfile содержит `USER 1000:1000` |
| 6 | Секреты вынесены в переменные окружения; `.env.example` содержит полный перечень |
| 7 | CORS ограничен: `GET, POST, OPTIONS`; `Content-Type, X-CSRF-Token` |
| 8 | Клиентская часть использует `credentials: 'include'`; зависимости `@react-keycloak/web`, `keycloak-js` удалены |
| 9 | Realm Keycloak экспортирован в `keycloak/realm-export.json` |
| 10 | Линтер `clippy` пройден без предупреждений: `#![deny(clippy::all, clippy::pedantic)]` |

---

## 8. Артефакты доказательства выполнения

| # | Артефакт |
|---|---|
| 1 | `docs/diagrams/c4_baseline.puml` + `docs/diagrams/img/c4_baseline.svg` |
| 2 | `docs/diagrams/c4_security.puml` + `docs/diagrams/img/c4_security.svg` |
| 3 | `auth/` — исходный код BFF-сервиса |
| 4 | `frontend/src/App.tsx`, `frontend/src/components/ReportPage.tsx` — миграция на cookie |
| 5 | `keycloak/realm-export.json` — экспорт realm |
| 6 | `ldap/config.ldif` — конфигурация LDAP |
| 7 | `docker-compose.yaml` — базовый контур |
| 8 | `.env.example` — шаблон переменных окружения |
