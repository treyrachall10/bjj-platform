# Backend

Rust modular monolith (Axum, Tokio). Architecture rules are in [`AGENTS.md`](../AGENTS.md) and [`docs/ARCHITECTURE.md`](../docs/ARCHITECTURE.md); the decisions behind this skeleton are in [ADR-0002](../docs/adr/0002-backend-workspace-and-composition-root.md) and, for errors and middleware, [ADR-0003](../docs/adr/0003-problem-details-and-middleware-stack.md).

## Run

```bash
cd backend
export BJJ_DATABASE_URL=postgres://bjj_dev:bjj_dev_password_not_a_secret@127.0.0.1:5432/bjj   # docker compose up -d --wait
BJJ_ENV=dev-local cargo run -p bjj-backend
curl http://127.0.0.1:8080/api/v1/health/live   # {"status":"ok"}
curl http://127.0.0.1:8080/api/v1/health/ready  # {"status":"ok"} with the database up, 503 without
```

The process stops gracefully on SIGTERM or SIGINT: it stops accepting connections, drains in-flight requests (for at most `BJJ_HTTP_REQUEST_TIMEOUT_SECS`), logs `shutdown complete` and exits 0. Invalid configuration exits 1 with a message that names every problem and never prints values.

## Validate

```bash
cd backend
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo build --workspace --locked
cargo test --workspace --locked
```

The toolchain is pinned in `rust-toolchain.toml`; `rustup` installs it on first use. Lints are set once in `[workspace.lints]` (`unsafe_code` forbidden; `unwrap`, `expect` and `panic` outside tests, `dbg!` and `todo!` rejected by clippy) and every crate opts in with `[lints] workspace = true`.

## Workspace

```text
backend/
  Cargo.toml                 workspace, shared dependency versions, lints
  app/                       package bjj-backend: composition root and binary
  modules/<module>/          bjj-account, bjj-gym, bjj-class-footage, bjj-personal-roll
  shared/<crate>/            shared technical crates; created by the slice that needs each
    http/                    bjj-http: Problem Details, request id, error-normalizing middleware
    observability/           bjj-observability: telemetry init and the HTTP trace and metrics layers
    uow/                     bjj-uow: database-independent Unit of Work (no SQLx)
    postgres/                bjj-postgres: pool, readiness ping, SQLx Unit of Work, database telemetry
```

A module crate exposes `pub fn routes() -> axum::Router` and depends on no other module crate. Only `app` depends on the module crates. Layer directories and contracts crates are added when the code that needs them exists. Members are globs, so a new crate needs no root manifest edit.

## `app` layout (contract for later slices)

```text
app/src/
  main.rs            load config -> init telemetry -> run -> exit code
  lib.rs             modules below; lets integration tests use the app
  config/{mod,http,telemetry,database,secret}.rs   one section file per concern
  composition.rs     constructs shared resources, services and state, returns the router
  http/{mod,layers,errors,health,v1}.rs
  server.rs          bind, serve, graceful shutdown
```

- `config/` is the only code that reads the process environment. A new section adds its own file and one field on `AppConfig`.
- `http/layers.rs` holds the single `stack()` function. Its doc comment lists the middleware order; each slice adds its layer at its position only.
- Module routers are merged in `http/v1.rs` and served under `/api/v1`.
- `composition::compose(&AppConfig)`, `http::router(&AppConfig)` and `layers::stack(router, &AppConfig)` already receive the configuration. M1-03 and M1-04 read their sections inside `stack()`, so these signatures do not change.

### Passing shared resources (the database pool)

Shared resources are built in `composition.rs`, not in `http/`. `compose` builds the `bjj_postgres::Database` from `config.database` (lazily, so the process starts with the database down) and applies it to the router `http::router(config)` returns with `.layer(Extension(database))`; the readiness handler extracts `Extension<Database>`. The extension layer is outermost, so it is available to every handler and middleware. No placeholder state type exists until a resource needs one.

### Middleware order, outermost first

1. request id (`x-request-id`: client value discarded, UUID v4 set, echoed on the response)
2. `Trace`
3. `HttpMetrics`
4. `problem_responses`
5. `CatchPanic`
6. `Cors`
7. `Timeout`
8. `BodyLimit`
9. reserved: JWT authentication (health endpoints stay exempt)

Metrics sit outside panic catching and timeouts so 500 and timeout responses are counted. `problem_responses` sits inside `Trace` so its log events carry the request span and trace id, and directly outside `CatchPanic` so it normalizes the errors of every layer below it. Only M1-04 (`Trace`, `HttpMetrics`) and M2 (JWT) add layers, at their position in `http/layers.rs::stack()`.

## Errors

Every 4xx and 5xx response is `application/problem+json` with `type` (`about:blank`), `title`, `status`, `detail` and `instance` (`urn:uuid:<x-request-id>`), including unmatched routes (404), wrong methods (405), extractor rejections (400, 415, 422), oversized bodies (413), timeouts (504) and handler panics (500). Any 5xx response is replaced by the generic problem for its status, whatever its content type, so `detail` is always fixed text; request data, headers and bodies are not logged.

A module maps its typed error to a problem in its presentation layer and never builds status codes elsewhere:

```rust
ProblemDetails::new(StatusCode::CONFLICT).with_detail("A gym with this name already exists.")
```

Return it (or a type whose `IntoResponse` produces it) from the handler; the middleware adds `instance`. Return errors as problems, not as ad-hoc JSON: a non-problem 4xx JSON body is passed through unchanged (5xx bodies never are).

## Configuration

All settings are environment variables. Defaults apply where listed; a missing required variable or an invalid value stops startup.

| Variable | Meaning | Default | Secret |
| --- | --- | --- | --- |
| `BJJ_ENV` | `dev-local`, `dev-cloud` or `production` | required | no |
| `BJJ_HTTP_BIND_ADDR` | listen address | `127.0.0.1:8080` | no |
| `BJJ_HTTP_REQUEST_TIMEOUT_SECS` | request timeout in seconds, positive integer; answered with 504; also bounds the shutdown drain | `30` | no |
| `BJJ_HTTP_MAX_BODY_BYTES` | request body limit in bytes, positive integer; answered with 413 | `1048576` | no |
| `BJJ_CORS_ALLOWED_ORIGINS` | comma-separated origins such as `http://localhost:3000` (`http` or `https`, host, optional port; one trailing `/` and default ports are accepted and dropped; no credentials, path, query, fragment or wildcard; no non-canonical forms such as `127.1` or Unicode hosts, write punycode); stored lowercase in canonical form; empty allows none | empty | no |
| `BJJ_DATABASE_URL` | PostgreSQL URL; with the Compose database: `postgres://bjj_dev:bjj_dev_password_not_a_secret@127.0.0.1:5432/bjj`. Validated at startup; errors name the variable and never print the URL. In `dev-cloud` and `production` the connection SQLx will open must use a final SSL mode of `require`, `verify-ca`, or `verify-full`, and must not target a loopback, `localhost`, IPv4-mapped loopback, or unix-socket host, including query `host` and `hostaddr`. Those environments also refuse process `PGHOST` or `PGHOSTADDR` when either would change the connection away from the URL. See [`docs/CONFIGURATION.md`](../docs/CONFIGURATION.md). | required | **yes** |
| `BJJ_DATABASE_MAX_CONNECTIONS` | pool size, positive integer (pool tuning is deferred) | `5` | no |
| `RUST_LOG` | `tracing` filter directives | dev-local: `debug` for application code, `info` for the HTTP and OpenTelemetry crates; otherwise `info` | no |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | OTLP/HTTP base URL, for example `http://127.0.0.1:4318` (`/v1/traces` etc. are appended). `http` only: `https` is rejected at startup until the Collector topology is decided. Unset exports nothing in dev-local; required in dev-cloud and production unless `OTEL_SDK_DISABLED=true` | unset | no |
| `OTEL_EXPORTER_OTLP_PROTOCOL` | only `http/protobuf` is supported | `http/protobuf` | no |
| `OTEL_EXPORTER_OTLP_HEADERS` | exporter credentials (`key=value,...`); read by the OpenTelemetry SDK, never held in `AppConfig` | unset | **yes** |
| `OTEL_SDK_DISABLED` | `true` states that this environment runs without telemetry export (conflicts with an endpoint) | `false` | no |
| `BJJ_TELEMETRY_ALLOW_NON_LOCAL_EXPORT` | `true` lets dev-local export to a host other than loopback, `localhost` or `otel-collector` (otherwise refused) | `false` | no |
| `OTEL_SERVICE_NAME`, `OTEL_RESOURCE_ATTRIBUTES` | resource attributes as `key=value,...`; `deployment.environment.name` is always `BJJ_ENV` and a different value is rejected | `bjj-backend`, none | no |
| `OTEL_TRACES_SAMPLER`, `OTEL_TRACES_SAMPLER_ARG` | only `parentbased_traceidratio` is supported; ratio from `0.0` to `1.0` | ratio `1.0` in dev-local and dev-cloud, `0.2` in production | no |
| `OTEL_METRIC_EXPORT_INTERVAL` | metric export period in milliseconds | `15000` in dev-local, `60000` otherwise | no |

Secret values are wrapped in `config::Secret`, whose `Debug` and `Display` print `<redacted>`.

## Telemetry

`bjj-observability` sets up logs, traces and metrics once at startup and exports them over OTLP/HTTP when an endpoint is configured ([ADR-0004](../docs/adr/0004-backend-observability-baseline.md)). Nothing in the application code depends on a particular backend.

```bash
# with the optional local stack (docker compose --profile observability up -d --wait)
BJJ_ENV=dev-local OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4318 cargo run -p bjj-backend
```

- **Logs** go to standard output: JSON lines in dev-cloud and production, human-readable in dev-local (coloured only on a terminal). The same events are exported over OTLP, with trace and span ids when emitted during a traced request.
- **Metrics:** `http.server.request.duration` (seconds, buckets 1 ms to 10 s) with `http.request.method`, `http.route` (template, or `unmatched`) and `http.response.status_code`. Always recorded, independent of trace sampling.
- **Traces:** one server span per request, named `METHOD route`, with the same three attributes and `request.id`. Health probes are metered but not traced. A request that matched no route is traced as `GET` with route `unmatched`.
- **Safety:** no headers, query strings, bodies or raw paths are attached to any signal. Export failures never affect requests; the console shows at most one warning per kind of problem every 30 seconds.
- **Shutdown:** all signals are flushed together within 3 seconds, then the process exits, even if the collector never answers.
- **Isolation:** dev-local refuses an export host other than loopback, `localhost` or `otel-collector` without `BJJ_TELEMETRY_ALLOW_NON_LOCAL_EXPORT=true`; dev-cloud and production refuse to start without an endpoint or `OTEL_SDK_DISABLED=true`.
- Standard SDK tunables such as `OTEL_BSP_SCHEDULE_DELAY` and `OTEL_EXPORTER_OTLP_TIMEOUT` are read by the OpenTelemetry SDK directly and are not part of the configuration above.
- Later slices create instruments with `bjj_observability::meter()`; the OpenTelemetry crates are pinned together in `[workspace.dependencies]` and must be bumped together.

## Health

`GET /api/v1/health/live` returns `200` with `{"status":"ok"}`. It checks no dependencies and needs no authentication.

`GET /api/v1/health/ready` returns `200` with `{"status":"ok"}` when PostgreSQL answers `SELECT 1` within 2 seconds, otherwise `503` with `application/problem+json` (generic detail, `instance` from the request id) and no connection details; the cause is logged as a fixed category (`pool_timeout`, `io`, `timeout`, ...). The backend starts and `/live` stays `200` while the database is down.

## Database and transactions

Decisions and rules: [ADR-0005](../docs/adr/0005-postgres-access-and-unit-of-work.md). In short:

- Application code, repository ports and (later) contracts crates depend on `bjj-uow` only. A use case does `let mut tx = uow.begin(ctx).await?; ...; tx.commit().await?;` where `ctx` is `None` for a top-level use case or `Some(&mut parent)` to join the caller's transaction. Only the owner commits; dropping without `commit` rolls back; a participant that does not commit dooms the owner's transaction.
- Repository implementations (infrastructure) reach the connection with `bjj_postgres::connection(&mut tx)`, qualify every table with its schema, never touch `search_path`, and wrap statements in `Database::observe("operation", ...)`.
- Read-only repository methods use `Database::pool()` and take no transaction.
- A contracts method takes `Option<&mut Transaction<'_>>` only when callers need atomicity with their own writes.
- **Async traits.** Object-safe async ports and contracts traits (`Arc<dyn Trait>`) use `#[async_trait]` from the `async-trait` crate; do not hand-write boxed futures. Native `async fn` in traits is fine where the trait is never used as `dyn`.

### Database tests

Start the database and export the URL. Without `BJJ_DATABASE_URL`, `cargo test --workspace --locked` ignores the database tests with the reason `BJJ_DATABASE_URL is not set`, unless `REQUIRE_DB_TESTS=1`, in which case they fail. See [`docs/TESTING.md`](../docs/TESTING.md).

```bash
docker compose up -d --wait            # from the repository root
export BJJ_DATABASE_URL=postgres://bjj_dev:bjj_dev_password_not_a_secret@127.0.0.1:5432/bjj
cd backend && cargo test --workspace --locked
```

Tests create uniquely named schemas and drop them; no migration or permanent schema exists.
