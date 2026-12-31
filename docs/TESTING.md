# Testing

Approved Project Foundation (M1) testing foundation. Decision D1 is recorded in [ADR-0001](adr/0001-m1-approved-decisions-index.md) and [ADR-0010](adr/0010-testing-foundation.md). Categories match [`ARCHITECTURE.md`](ARCHITECTURE.md) section 16.

There is **no coverage target** until one is requested. Load testing is out of scope for M1.

## Commands

Run backend commands from `backend/`. Run frontend commands from `frontend/` with Node 26 (`nvm use`).

| Area | Command |
| --- | --- |
| Backend format | `cargo fmt --all -- --check` |
| Backend lint | `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` |
| Backend build | `cargo build --workspace --locked` |
| Backend tests (unit, API, architecture, database) | `cargo test --workspace --locked` |
| Frontend lint | `npm run lint` |
| Frontend types | `npm run typecheck` |
| Frontend unit tests | `npm test` |
| Frontend smoke | `npm run test:e2e` |
| Frontend production build (repeat per env config) | `npm run build:local`, `npm run build:cloud`, `npm run build:production` |

Database tests need Compose PostgreSQL:

```bash
docker compose up -d --wait
export BJJ_DATABASE_URL=postgres://bjj_dev:bjj_dev_password_not_a_secret@127.0.0.1:5432/bjj
```

When `BJJ_DATABASE_URL` is absent and `REQUIRE_DB_TESTS` is not `1`, each database test is **ignored** with the reason `BJJ_DATABASE_URL is not set`. Default `cargo test --workspace --locked` output shows `ignored, BJJ_DATABASE_URL is not set` and a non-zero ignored count. Those tests are not reported as ordinary passes. Set `REQUIRE_DB_TESTS=1` to fail instead of ignoring when the URL is absent. M1-11 will set `REQUIRE_DB_TESTS=1` in CI.

`npm run test:e2e` starts the frontend dev server (`npm run dev:local`) if one is not already running. Install the browser once with `npx playwright install chromium`.

## Test pyramid

| Category | What it covers | Tooling |
| --- | --- | --- |
| Unit | Isolated logic and business rules | Backend: `#[test]` / `#[tokio::test]` next to the code. Frontend: Vitest and Testing Library |
| Integration | Repositories, application services, infrastructure | Real PostgreSQL. Hand-written fakes for ports |
| API | HTTP behaviour, error contracts, later authentication and authorization | `tower::ServiceExt::oneshot` |
| Architecture | Module boundaries and dependency rules | `cargo_metadata` plus a path-based source check (`backend/app/tests/architecture.rs`) |
| End-to-end | Complete user workflows | Playwright. M1 ships one smoke spec |
| Load | Performance and scalability | Not in M1; approach still open |

## What each layer may touch

- **Domain** tests use no HTTP types and no database.
- **Application** tests use hand-written fakes of ports. No mock framework.
- **Repository / infrastructure** tests run against real PostgreSQL. They create uniquely named schemas or tables and drop them. M1 has no migrations.
- **Presentation / API** tests drive the router with `tower::ServiceExt::oneshot`. They assert status, `application/problem+json`, and headers.
- **Architecture** tests read Cargo metadata and module sources. They do not start the server.

## Layout and naming

- Backend unit tests live in `#[cfg(test)]` modules next to the code.
- Backend integration and API tests live in the crate's `tests/` directory.
- Shared database-test policy lives in `bjj-test-support`. Mark each database test with `#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]` and call `bjj_test_support::database_url()`. The crate `build.rs` sets `bjj_skip_db_tests` when the URL is absent and `REQUIRE_DB_TESTS` is not `1`. Libtest then ignores the test with a visible reason.
- Architecture rules are tables in `backend/app/tests/architecture.rs`. Add a row when a new layer crate appears.
- Frontend unit tests live under `frontend/tests/` as `*.test.ts` or `*.test.tsx`.
- Playwright specs live under `frontend/tests/e2e/`.
- Test names state the condition and the expected result.

## Database isolation

Each database test that needs its own objects creates uniquely named schemas (see `bjj-postgres` tests) and drops them afterwards. Tests share one Compose database. They must not rely on leftover rows or on `search_path`.

## Assertion helpers

- Problem Details: assert `application/problem+json`, the five RFC 9457 fields, and `instance` = `urn:uuid:<x-request-id>`.
- Telemetry: `backend/app/tests/support` starts a fake OTLP receiver. `Receiver::metric_has_attributes` checks that a request recorded the expected metric attributes. Reuse it when a feature adds telemetry.

## Architecture rules enforced today

- Module crates do not depend on other module implementation crates. They may depend on `*_contracts` crates when those exist.
- `*_contracts` crates may depend on `bjj-uow`.
- Shared crates do not depend on modules or contracts.
- Only `bjj-backend` depends on module implementations.
- `bjj-uow` and application-facing crates (`bjj-uow` and `*_contracts`) do not depend on `sqlx` or `axum`.
- Application code inside a module crate (everything under `src/` except `src/infrastructure/` and `src/infrastructure.rs`) must not mention `sqlx` or `bjj_postgres`. A dependency-only check cannot enforce this while a module is a single crate ([ADR-0005](adr/0005-postgres-access-and-unit-of-work.md)).
- The workspace crate graph has no cycles.

A forbidden edge fails with a message that names the rule and the crates, for example `bjj-gym -> bjj-account`.

## Out of scope

Coverage thresholds, load tests, mutation tests, contract-test suites, and a full end-to-end suite. `cargo-nextest` is optional and is not required.
