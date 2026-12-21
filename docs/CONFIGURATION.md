# Configuration

One way to configure `dev-local`, `dev-cloud` and `production`. The same backend binary and the same frontend build process run in all three; only configuration changes. There is no config crate and no secrets provider in M1 (decision D3, [ADR-0009](adr/0009-environment-configuration-and-secrets.md)).

## How values are loaded

1. The process reads **environment variables**. Backend code reads them only in `backend/app/src/config/`. Frontend code reads them only in `frontend/src/shared/utils/env.ts`. Compose reads them from the shell and from the git-ignored root `.env`.
2. Committed **non-secret** files supply defaults for a named environment:
   - backend: `config/{dev-local,dev-cloud,production}.env`
   - frontend: `frontend/env/{dev-local,dev-cloud,production}.env`
3. **Precedence:** a variable already set in the real environment wins over the file. Files never override an exported value.
4. **Secrets** are never committed. Locally they come from untracked `config/*.secrets.env` (git-ignored). In `dev-cloud` and `production` they come from platform-provided environment variables. The secrets provider and any loading tool are not decided.

Each backend env file sets `BJJ_ENV` to the environment named by the file. Loading `config/production.env` or `config/dev-cloud.env` under `BJJ_ENV=dev-local`, or the reverse, is an env-label mismatch and must be refused before the process starts. The backend test `backend/app/tests/config_files.rs` is the executable form of that loader.

### Local backend (dev-local)

From the repository root, after `docker compose up -d --wait`:

```bash
# Apply config/dev-local.env without overriding variables already exported.
set -a
# shellcheck source=/dev/null
. ./config/dev-local.env
set +a
# Secrets: create this file yourself; it is git-ignored.
#   BJJ_DATABASE_URL=...   (see .env.example for the Compose URL)
set -a
[ -f ./config/dev-local.secrets.env ] && . ./config/dev-local.secrets.env
set +a
cd backend && cargo run -p bjj-backend
```

If you sourced a file after exporting `BJJ_ENV`, re-export the intended `BJJ_ENV` last, and do not mix a file whose `BJJ_ENV` disagrees with the process.

`BJJ_DATABASE_URL` for Compose is documented in `.env.example`. Those credentials are development-only.

### Cloud (dev-cloud and production)

Do not copy `config/*.env` onto a host as a secret store. Inject the same keys as environment variables. `BJJ_DATABASE_URL` in those environments must include `sslmode=require`, `sslmode=verify-ca`, or `sslmode=verify-full`, and must not point at a loopback or `localhost` database. The default SQLx mode `prefer` can fall back to plaintext and is rejected.

Until a real Collector endpoint exists, cloud files use `*.example` placeholder hosts. `https` OTLP endpoints are rejected until Collector topology is decided ([ADR-0004](adr/0004-backend-observability-baseline.md)).

### Frontend

`frontend/scripts/with-env.mjs` loads `frontend/env/<name>.env` with Node's `process.loadEnvFile` (existing variables win), then runs Next.js. `npm run dev:local`, `dev:cloud`, `build:production` and the matching `start:*` scripts select the file. See [frontend/README.md](../frontend/README.md) and [ADR-0008](adr/0008-frontend-foundation.md).

## Per-environment behaviour

| | `dev-local` | `dev-cloud` | `production` |
| --- | --- | --- | --- |
| Backend file | `config/dev-local.env` | `config/dev-cloud.env` | `config/production.env` |
| Frontend file | `frontend/env/dev-local.env` | `frontend/env/dev-cloud.env` | `frontend/env/production.env` |
| Log filter (`RUST_LOG` default) | `debug` for application crates; `info` for HTTP and OpenTelemetry crates | `debug` with the same crate clamp in the committed file; code default without a file is `info` | `info` |
| Trace sampler arg | `1.0` | `1.0` | `0.2` (starting with `1.0` logs a warning and still starts) |
| Metric export interval | `15000` ms | `60000` ms | `60000` ms |
| OTLP export | optional; unset exports nothing; non-local hosts refused unless `BJJ_TELEMETRY_ALLOW_NON_LOCAL_EXPORT=true` | endpoint required, or `OTEL_SDK_DISABLED=true` | same as `dev-cloud` |
| Database TLS | SQLx default (`prefer`) is allowed for the local Compose database | `sslmode=require` or stricter | same as `dev-cloud` |
| Database host | loopback Compose port | must not be loopback or `localhost` | same as `dev-cloud` |
| Secrets | untracked `config/*.secrets.env` or the shell | platform environment variables | platform environment variables |

Startup logs the environment, bind address, log level (the first `RUST_LOG` directive) and sampler ratio at INFO. Secret values are never logged.

## Variable catalog

A name appears here only if configuration, Compose, the frontend, or the OpenTelemetry SDK reads it. `backend/app/tests/config_files.rs` checks that this catalog and those readers stay aligned.

### Backend (typed `AppConfig` and startup)

| Variable | Meaning | Default | Secret |
| --- | --- | --- | --- |
| `BJJ_ENV` | `dev-local`, `dev-cloud` or `production`. Must match the env file being loaded. | required | no |
| `BJJ_HTTP_BIND_ADDR` | listen address | `127.0.0.1:8080` | no |
| `BJJ_HTTP_REQUEST_TIMEOUT_SECS` | request timeout in seconds, positive integer | `30` | no |
| `BJJ_HTTP_MAX_BODY_BYTES` | request body limit in bytes | `1048576` | no |
| `BJJ_CORS_ALLOWED_ORIGINS` | comma-separated browser origins; empty allows none | empty | no |
| `BJJ_DATABASE_URL` | PostgreSQL URL. Validated at startup; errors name the variable and never print the URL. Cloud environments require `sslmode=require` or stricter and a non-local host. | required | **yes** |
| `BJJ_DATABASE_MAX_CONNECTIONS` | pool size, positive integer (pool tuning is deferred) | `5` | no |
| `RUST_LOG` | `tracing` filter directives | per environment (table above) | no |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | OTLP/HTTP base URL. `http` only. Unset exports nothing in `dev-local`. Required in cloud unless `OTEL_SDK_DISABLED=true`. | unset | no |
| `OTEL_EXPORTER_OTLP_PROTOCOL` | only `http/protobuf` | `http/protobuf` | no |
| `OTEL_EXPORTER_OTLP_HEADERS` | exporter credentials (`key=value,...`); read by the OpenTelemetry SDK, never held in `AppConfig` | unset | **yes** |
| `OTEL_SDK_DISABLED` | `true` states that this environment runs without telemetry export; conflicts with an endpoint | `false` | no |
| `BJJ_TELEMETRY_ALLOW_NON_LOCAL_EXPORT` | `true` lets `dev-local` export to a host other than loopback, `localhost` or `otel-collector` | `false` | no |
| `OTEL_SERVICE_NAME` | service name resource attribute | `bjj-backend` | no |
| `OTEL_RESOURCE_ATTRIBUTES` | extra resource attributes as `key=value,...`; `deployment.environment.name` must match `BJJ_ENV` or be omitted | none | no |
| `OTEL_TRACES_SAMPLER` | only `parentbased_traceidratio` | `parentbased_traceidratio` | no |
| `OTEL_TRACES_SAMPLER_ARG` | head sampling ratio from `0.0` to `1.0` | `1.0` / `1.0` / `0.2` | no |
| `OTEL_METRIC_EXPORT_INTERVAL` | metric export period in milliseconds | `15000` in `dev-local`, `60000` otherwise | no |

The OpenTelemetry SDK also reads these directly; they are not part of `AppConfig`:

| Variable | Meaning | Secret |
| --- | --- | --- |
| `OTEL_EXPORTER_OTLP_TIMEOUT` | exporter timeout | no |
| `OTEL_BSP_SCHEDULE_DELAY` | trace batch schedule delay (and other `OTEL_BSP_*` tunables) | no |
| `OTEL_BLRP_SCHEDULE_DELAY` | log batch schedule delay (and other `OTEL_BLRP_*` tunables) | no |

Unsafe combinations that fail startup (tested): `dev-local` exporting to a non-local OTLP host without the override; `dev-cloud` or `production` with neither an endpoint nor `OTEL_SDK_DISABLED=true`; `OTEL_SDK_DISABLED=true` together with an endpoint; cloud `BJJ_DATABASE_URL` without a strict `sslmode` or with a local host; env-file `BJJ_ENV` disagreeing with the process.

### Frontend

Anything `NEXT_PUBLIC_*` is inlined into the browser bundle and is public.

| Variable | Meaning | Secret |
| --- | --- | --- |
| `NEXT_PUBLIC_APP_ENV` | `dev-local`, `dev-cloud` or `production` | no |
| `NEXT_PUBLIC_API_BASE_URL` | backend origin. `dev-cloud` and `production` require `https` and a non-local DNS host. | no |

### Compose (dev-local only)

| Variable | Meaning | Default | Secret |
| --- | --- | --- | --- |
| `BJJ_DB_USER` | PostgreSQL user | documented in `.env.example` | no (development-only) |
| `BJJ_DB_PASSWORD` | PostgreSQL password | documented in `.env.example` | no (development-only; not reused in cloud) |
| `BJJ_DB_NAME` | PostgreSQL database name | `bjj` | no |
| `BJJ_DB_PORT` | host port published on `127.0.0.1` | `5432` | no |
| `BJJ_GRAFANA_PORT` | Grafana host port (observability profile) | `3300` | no |
| `BJJ_GRAFANA_ADMIN_PASSWORD` | Grafana admin password (observability profile) | documented in `.env.example` | no (development-only) |
| `BJJ_OTLP_GRPC_PORT` | Collector OTLP gRPC host port | `4317` | no |
| `BJJ_OTLP_HTTP_PORT` | Collector OTLP HTTP host port | `4318` | no |

## How to add a setting

1. Add a field to the matching backend section (`config/http.rs`, `telemetry.rs`, `database.rs`) or create a new section file and one field on `AppConfig`. Read the variable only through the config `Reader`. Do not scatter `std::env::var`.
2. Validate it with the rest of configuration; collect every problem; never put a secret or raw value in the error text. Wrap secrets in `config::Secret`.
3. Give it a default or mark it required. Put the non-secret value in each `config/*.env` file when the environments differ. Put secrets only in untracked local files or platform environment variables.
4. Add a row to the catalog above, a unit test for valid, invalid and redacted cases, and a mention in `backend/README.md` if the run instructions change.
5. Do not add a config crate, a dotenv crate, or a secrets-manager client until those decisions are approved.

Frontend settings follow the same catalog rule: add the name to `frontend/src/shared/utils/env.ts`, the three `frontend/env/*.env` files, and this document. Compose settings go in `compose/*.yaml`, `.env.example`, and this document.

## Secret scanning

`.gitleaks.toml` extends the default Gitleaks rules and adds rules for the documented development-only database credentials. Those credentials are allowlisted only on `.env.example`, `config/dev-local.env` (if present there), the matching ADRs, and the earlier local-development files that already name them (Compose, backend README, local Grafana README). They must not appear in `config/dev-cloud.env`, `config/production.env`, or the cloud frontend env files.
