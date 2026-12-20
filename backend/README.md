# Backend

Rust modular monolith (Axum, Tokio). Architecture rules are in [`AGENTS.md`](../AGENTS.md) and [`docs/ARCHITECTURE.md`](../docs/ARCHITECTURE.md); the decisions behind this skeleton are in [ADR-0002](../docs/adr/0002-backend-workspace-and-composition-root.md).

## Run

```bash
cd backend
BJJ_ENV=dev-local cargo run -p bjj-backend
curl http://127.0.0.1:8080/api/v1/health/live   # {"status":"ok"}
```

The process stops gracefully on SIGTERM or SIGINT: it stops accepting connections, drains in-flight requests, logs `shutdown complete` and exits 0. Invalid configuration exits 1 with a message that names every problem and never prints values.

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
```

A module crate exposes `pub fn routes() -> axum::Router` and depends on no other module crate. Only `app` depends on the module crates. Layer directories and contracts crates are added when the code that needs them exists. Members are globs, so a new crate needs no root manifest edit.

## `app` layout (contract for later slices)

```text
app/src/
  main.rs            load config -> init logging -> run -> exit code
  lib.rs             modules below; lets integration tests use the app
  config/{mod,http,secret}.rs   one section file per concern (telemetry and database arrive with their slices)
  composition.rs     constructs shared resources, services and state, returns the router
  http/{mod,layers,health,v1}.rs
  server.rs          bind, serve, graceful shutdown
  logging.rs         startup logging, replaced by the observability init
```

- `config/` is the only code that reads the process environment. A new section adds its own file and one field on `AppConfig`.
- `http/layers.rs` holds the single `stack()` function. Its doc comment lists the middleware order; each slice adds its layer at its position only.
- Module routers are merged in `http/v1.rs` and served under `/api/v1`.
- `composition::compose(&AppConfig)`, `http::router(&AppConfig)` and `layers::stack(router, &AppConfig)` already receive the configuration. M1-03 and M1-04 read their sections inside `stack()`, so these signatures do not change.

### Passing shared resources (M1-05 database pool)

Shared resources are built in `composition.rs`, not in `http/`. The pool is handed to handlers without changing any signature above: `compose` builds it from `config.database` and applies it to the router `http::router(config)` returns, for example `http::router(config).layer(axum::Extension(pool))`, and the readiness handler extracts `Extension<PgPool>`. The extension layer is outermost, so it is available to every handler and middleware. No placeholder state type exists until a resource needs one; M1-05's design note may choose typed `State` instead, and then changes only the `Router` type parameters inside `http/`.

### Middleware order, outermost first

1. `SetRequestId` / `PropagateRequestId`
2. `Trace`
3. `HttpMetrics`
4. `CatchPanic`
5. `Cors`
6. `Timeout`
7. `BodyLimit`
8. reserved: JWT authentication (health endpoints stay exempt)

Metrics sit outside panic catching and timeouts so 500 and timeout responses are counted.

## Configuration

All settings are environment variables. Defaults apply where listed; a missing required variable or an invalid value stops startup.

| Variable | Meaning | Default | Secret |
| --- | --- | --- | --- |
| `BJJ_ENV` | `dev-local`, `dev-cloud` or `production` | required | no |
| `BJJ_HTTP_BIND_ADDR` | listen address | `127.0.0.1:8080` | no |
| `BJJ_HTTP_REQUEST_TIMEOUT_SECS` | request timeout, positive integer (used by M1-03) | `30` | no |
| `BJJ_HTTP_MAX_BODY_BYTES` | request body limit, positive integer (used by M1-03) | `1048576` | no |
| `BJJ_CORS_ALLOWED_ORIGINS` | comma-separated origins such as `http://localhost:3000` (`http` or `https`, host, optional port; one trailing `/` and default ports are accepted and dropped; no credentials, path, query, fragment or wildcard; no non-canonical forms such as `127.1` or Unicode hosts, write punycode); stored lowercase in canonical form; empty allows none (used by M1-03) | empty | no |
| `RUST_LOG` | `tracing` filter directives | `debug` in dev-local, `info` otherwise | no |

Secret values are wrapped in `config::Secret`, whose `Debug` and `Display` print `<redacted>`.

## Health

`GET /api/v1/health/live` returns `200` with `{"status":"ok"}`. It checks no dependencies and needs no authentication. Readiness arrives with the database (M1-05).
