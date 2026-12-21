# ADR-0010: Testing foundation

- Status: Accepted
- Date: 2026-12-21
- Approved by: Project owner (repository owner), through decision D1 of the M1 plan; see [ADR-0001](0001-m1-approved-decisions-index.md)

## Context

M1-10 delivers a working test harness and written standards so later slices ship tests the same way. `docs/ARCHITECTURE.md` section 16 lists the test categories. D1 chose the tools. M1-05 left database tests that skipped with a note when `BJJ_DATABASE_URL` was unset, and recorded that a dependency-only check cannot keep SQLx out of application code while a module is a single crate.

## Decision

- Backend tests use `cargo test` with `#[tokio::test]`. API tests use `tower::ServiceExt::oneshot`. Database tests use real PostgreSQL (Compose locally). Ports are faked by hand; there is no mock framework. Architecture tests use `cargo_metadata`. `cargo-nextest` is optional.
- Frontend unit tests use Vitest and Testing Library. Playwright is the browser-automation tool and runs one smoke spec in M1.
- There is no coverage threshold.
- Database tests are marked with `#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]` and call `bjj_test_support::database_url()`. The package `build.rs` sets `bjj_skip_db_tests` when `BJJ_DATABASE_URL` is absent and `REQUIRE_DB_TESTS` is not `1`. Libtest then ignores those tests with that reason, which default `cargo test --workspace --locked` output shows. If `REQUIRE_DB_TESTS=1` and the URL is absent, the tests run and fail.
- Architecture rules live in a data-driven table in `backend/app/tests/architecture.rs`. `*_contracts` crates may depend on `bjj-uow`. `bjj-uow` and application-facing crates must not depend on `sqlx` or `axum`. Application code in a module crate is kept off SQLx and `bjj-postgres` by a path-based source check; infrastructure paths (`src/infrastructure/`, `src/infrastructure.rs`) are allowed.
- Standards and commands are in [`docs/TESTING.md`](../TESTING.md).

## Alternatives considered

- `sqlx::test`, `testcontainers-rs`, `mockall`, and coverage tools: listed in D1 and not chosen.
- Jest instead of Vitest: not chosen in D1.
- Skipping database tests with no message, or always requiring the database: rejected so local `cargo test` still works and CI cannot miss the database.

## Consequences

- Later slices add tests in their own crates using these conventions.
- CI (M1-11) must set `BJJ_DATABASE_URL` and `REQUIRE_DB_TESTS=1`.
- When modules split into layer crates, add architecture-rule rows for those crates.
- Coverage targets and the load-testing approach stay open.
