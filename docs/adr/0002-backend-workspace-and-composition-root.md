# ADR-0002: Backend workspace, composition root and liveness

- Status: Accepted
- Date: 2026-12-20
- Approved by: Project owner (repository owner), through the approved M1 Project Foundation plan, slice M1-02, and decisions D3, D6, D8 and D10 of that plan (indexed in [ADR-0001](0001-m1-approved-decisions-index.md))

## Context

M1-02 delivers the first runnable backend: a Cargo workspace, the composition root, typed configuration, the four business-module crates, `/api/v1` and the liveness endpoint. Later M1 slices (error model and middleware, observability, PostgreSQL) build on its file layout, so the choices below must stay stable. `AGENTS.md` requires a modular monolith, no config framework, and no empty layers or speculative crates.

## Decision

- **Layout (D8).** Workspace root `backend/Cargo.toml`, with `app/` (package `bjj-backend`, binary `bjj-backend`), `modules/*` and `shared/*`. Members are globs so a new crate needs no root edit; `shared/.gitkeep` keeps the `shared/*` glob valid until the first shared crate exists, because Cargo rejects a glob that matches nothing. Module crates `bjj-account`, `bjj-gym`, `bjj-class-footage` and `bjj-personal-roll` are single-file crates whose only public item is `routes() -> axum::Router`. Each documents the PostgreSQL schema it will own (`account`, `gym`, `class_footage`, `personal_roll`). They depend on no other module; only `app` depends on them. No contracts crates and no layer directories exist yet.
- **`app` is a library plus a thin binary.** `main.rs` only loads configuration, initializes logging, calls `server::run` and maps the result to an exit code. Everything else lives in `lib.rs` modules so integration tests (including the M1-09 and M1-10 tests that live under `app/tests/`) can use the code.
- **Configuration (D3).** Plain environment variables parsed into a typed `AppConfig` in `app/src/config/`, the only place that reads the environment. No config crate. `BJJ_ENV` is required and one of `dev-local`, `dev-cloud`, `production`. Other variables have defaults (see `backend/README.md`). Validation collects every problem into one error. Messages name the variable and the expectation and never the value, since a value may be secret. `Secret<T>` redacts `Debug` and `Display`. The log filter variable is `RUST_LOG` (the plan left `RUST_LOG` or `BJJ_LOG_FILTER` open); default `debug` in dev-local and `info` elsewhere, matching the `AGENTS.md` level table. CORS origins, timeout and body limit are parsed and validated here but consumed by M1-03. CORS origins are parsed with the `url` crate and then held to CORS rules: `http` or `https` only, a host, no credentials, query or fragment, no path other than a single `/`, port 1 to 65535, no wildcard, and the input must equal the canonical origin the parser produced (only letter case, one trailing `/` and an explicit default port may differ). The stored value is the canonical `scheme://host[:port]` with no trailing slash and no default port, which is what a browser sends in `Origin`. The equality check exists because the WHATWG parser is lenient (backslash repair, stripped tabs and newlines, percent-decoding, IDNA, IPv4 shorthand such as `127.1`, `http:example.com`); without it that leniency would widen what is accepted.
- **Routing (D10).** Module routers are merged in `http/v1.rs` and nested under `/api/v1`. `GET /api/v1/health/live` returns `200 {"status":"ok"}` (camelCase DTO), has no dependencies and no authentication. `http/layers.rs` holds the single `stack()` function and the fixed middleware order; it applies no layers in this slice.
- **Shutdown.** SIGTERM or SIGINT triggers axum graceful shutdown, which drains in-flight requests. Startup, listening, signal received (with signal name), shutdown complete and startup failure are logged with structured fields. Exit code is 0 on a signalled shutdown and 1 on failure.
- **Toolchain and lints.** `rust-toolchain.toml` pins Rust 1.100.1 (latest stable at implementation time), edition 2024, `rust-version = "1.100"`. Workspace lints forbid `unsafe_code`, deny `dbg!` and `todo!`, and warn on `unwrap`, `expect` and `panic` outside tests; CI and local runs use `-D warnings`.
- **Dependencies.** `axum`, `tokio`, `serde`, `thiserror`, `tracing`, `tracing-subscriber` (with `env-filter`) and `url` (default features off) in `app`; `axum` in module crates; `serde_json` and `tower` (`util`) as dev-dependencies for tests. `tower-http` is not added until M1-03 uses it. Axum keeps its default features.
- **Why `url`.** Project rule: prefer an established library over custom utility code. `url` (servo/rust-url, MIT OR Apache-2.0, current stable 2.5.9, the WHATWG URL parser used across the Rust ecosystem) replaced about 60 lines of hand-written host, port and IPv6 parsing. It is not a dependency of the existing stack, so it is new: with default features off it still adds `idna` and its ICU4X normalization data crates, 26 crates in `Cargo.lock` in total, all build-time only for this one parser. No `url` feature removes `idna`.
- **Out of scope here (D6, D14 and later slices).** Middleware, error model, telemetry export, database, OpenAPI, Dockerfile, auth, `cargo-deny` and CI.

## Alternatives considered

- Binary-only `app` crate: simpler, but the integration tests planned for `app/tests/` could not import the configuration or router.
- A config crate (`figment`, `config`): rejected by D3.
- Keep hand-written origin parsing, or use `http::Uri` (already a dependency through axum): a stricter parser with no IDNA, percent-decoding or IPv4 rewriting, so it would need fewer compensating checks and add no crates. Not chosen because the project rule asks for the established URL parser; the hand-written version is what `url` replaced. `http::Uri` remains a lighter option if the 26 extra crates become a concern.
- Creating module crates later: rejected by D8; the skeleton lets the architecture test enforce boundaries from the start.
- `BJJ_LOG_FILTER`: a project-specific name for no benefit; `RUST_LOG` is what `tracing` tooling expects.
- Omitting `shared/*` from `members` until needed: would make the first three shared-crate slices edit the same line in parallel.

## Consequences

- Later slices extend `config/`, `composition.rs`, `http/layers.rs` and `main.rs` at the marked points only.
- `&AppConfig` is threaded through `composition::compose`, `http::router` and `layers::stack` although none reads it yet, so M1-03 to M1-05 add their configuration without changing these signatures. Shared resources such as the M1-05 pool are applied in `composition.rs` (documented in `backend/README.md`); the pool needs no new parameter.
- No license is set in `[workspace.package]` because the repository has none; `publish = false` is set. Choosing a license is left to the owner.
- Origins with a Unicode host must be written as punycode, and non-canonical hosts (`127.1`, `[0:0:0:0:0:0:0:1]`) are rejected rather than normalized, so what is configured is exactly what is compared against `Origin`.
- Request-body, timeout and CORS settings are validated at startup but have no effect until M1-03.
- Logging initialization in `logging.rs` is temporary; M1-04 replaces it and must keep the startup and shutdown log lines.

### Follow-ups left for later slices

- Log output uses `tracing-subscriber` defaults, including ANSI colour codes. M1-04 replaces `logging.rs` and must emit JSON outside dev-local.
- Graceful drain has no upper bound. M1-03's timeout layer bounds request duration; revisit with the deployment platform's termination grace period.
- Shutdown through real SIGTERM and SIGINT was verified by hand; automated tests drive shutdown with a channel. Add a signal-path test if one becomes worthwhile (M1-05 or M1-11).
- `AppConfig` has no secret field yet. The slice that adds the first one (M1-05, `BJJ_DATABASE_URL`) must add a test that `AppConfig`'s `Debug` output redacts it; the current test uses a stand-in struct.
