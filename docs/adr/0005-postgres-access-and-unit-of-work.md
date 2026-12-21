# ADR-0005: PostgreSQL access, readiness and Unit of Work

- Status: Accepted
- Date: 2026-12-20
- Approved by: Project owner (repository owner), through the approved M1 plan (slice M1-05, decisions D1, D5 and D9 of [ADR-0001](0001-m1-approved-decisions-index.md)), the independent review of the Unit of Work design note and the owner's answers to its five questions, and the owner's decision to use `async-trait` for object-safe async traits

## Context

M1-05 delivers the persistence foundation with no business tables: the connection pool, a readiness check, the Unit of Work (D9) and database telemetry. `AGENTS.md` and `docs/ARCHITECTURE.md` section 7.4 require a database-independent Unit of Work trait with the SQLx implementation in infrastructure, transaction boundaries in application use cases, reuse of a supplied transaction context, commit and rollback by the owner only, participants that propagate failure, lifecycle encapsulated in the abstraction and no ownership flags or boilerplate in services. The open tension was how a context can cross application code and contracts crates without exposing `sqlx::Transaction`.

## Decision

### Crates

- `bjj-uow` (`backend/shared/uow`): depends on `async-trait` and `thiserror` only. No SQLx, no Axum. A test (`tests/dependencies.rs`, via `cargo_metadata`) fails if it ever depends on a database or web framework crate. M1-10 generalises such checks.
- `bjj-postgres` (`backend/shared/postgres`): the only shared crate that knows SQLx. It owns the pool (`Database`), the readiness ping, the SQLx Unit of Work (`PostgresUnitOfWork`) and the telemetry.

### The transaction context

`bjj_uow::Transaction<'_>` is an opaque context. Application services, repository ports and contracts methods name only `bjj-uow` types. It carries a type-erased `TransactionBackend`, which `bjj-postgres` implements around `sqlx::Transaction`. Repository implementations (infrastructure) obtain the connection with `bjj_postgres::connection(&mut tx)`, which downcasts the backend; a context from another backend yields `UowError::ForeignContext` (a wiring bug) and never panics.

`UnitOfWork` has one required method, `begin_root`, and a provided `begin(parent: Option<&mut Transaction>)` that joins `parent` or starts a root once, so implementations cannot forget the reuse rule. It is object safe, so services hold `Arc<dyn UnitOfWork>`.

Service shape, identical for owner and participant, with no flags:

```rust
let mut tx = self.uow.begin(ctx).await?;      // None for a top-level use case
self.repo.insert(&mut tx, &entity).await?;
tx.commit().await?;
```

### Semantics

- `begin(None)` starts a transaction owned by the returned value. `begin(Some(parent))` joins the parent's single transaction at any depth, with no database call and no savepoint.
- Only the owner commits or rolls back. A participant's `commit` records success and does nothing else.
- Dropping the owner without committing (an error return with `?`, a cancelled future) rolls back. An owner that returns `Ok` without calling `commit` also rolls back silently, so every use-case test must assert the committed state.
- A participant dropped, or rolled back, without committing marks the transaction rollback-only. The owner's `commit` then rolls back and returns `UowError::RollbackOnly`, even if a caller swallowed the participant's error. `begin(Some(parent))` on an already rollback-only parent fails fast. Consequence: a participant's recoverable error (such as NotFound) also dooms the transaction; "try X, fall back to Y" would need savepoints, which are not used (sqlx savepoints would let a participant roll back, which `AGENTS.md` forbids).
- Using the transaction needs `&mut`, so two repository futures cannot run concurrently inside one transaction; PostgreSQL allows one statement at a time per connection anyway.
- `commit` and `rollback` of the SQLx backend run in a spawned task and the caller awaits it, so a request cancelled during COMMIT cannot abandon it half sent. A cancelled caller never learns the outcome. A statement cancelled mid-flight keeps running on the server until it ends (the connection returns to the pool, after the queued ROLLBACK, only then); a `statement_timeout` would bound that and belongs to the deferred pool tuning.

### Conventions for repositories and contracts

1. **Reads.** Read-only repository methods use `Database::pool()` and take no `Transaction`. Only writes, or reads that must see the caller's uncommitted writes, take `&mut Transaction`. Repositories do not branch on `Option<&mut Transaction>`.
2. **Contracts.** A contracts method takes `Option<&mut Transaction<'_>>` only when its callers need atomicity with their own writes. The default is module-local transactions with no context parameter.
3. **Schemas.** Every table is schema-qualified (`gym.members`). `search_path` is never relied on or changed on a pooled connection, because a participating module runs on another module's connection and a session-level `SET` would leak to the next pool user. `SET LOCAL` is allowed only inside a transaction.
4. **Statements.** Repositories wrap each statement in `Database::observe("operation", ...)` (child span plus duration). Operation names are fixed strings; never SQL text, parameters or values.
5. **Dependency rules (for M1-10).** `sqlx` and `bjj_postgres` may be referenced only from infrastructure code of a module, which a single module crate cannot enforce by dependency alone, so M1-10 adds a path-based check next to the `cargo_metadata` rules. `*_contracts` crates may depend on `bjj-uow`. `Transaction::from_backend` and `Transaction::downcast_mut` are public only for infrastructure crates and are documented as such.

### Async trait convention (M2 and later)

Ports (repository traits) and contracts traits that are injected as `Arc<dyn Trait>` use the `async-trait` crate: `#[async_trait] pub trait GymRepository: Send + Sync { async fn find(&self, ...) -> ...; }`. `bjj-uow` itself uses it for `UnitOfWork` and `TransactionBackend`, so no hand-written future alias exists in the workspace. Native `async fn` in traits remains fine for traits that are used only through generics and never as `dyn`.

Why a dependency: `dyn` ports need boxed futures, and without the macro every method signature becomes `Pin<Box<dyn Future<Output = ..> + Send + '_>>` with explicit lifetimes and a `Box::pin(async move { .. })` at every implementation, dozens of times by M2. `async-trait` (dtolnay, MIT or Apache-2.0, 0.1.x, one proc-macro crate whose dependencies `syn`, `quote` and `proc-macro2` are already in the build) is the established answer and the boxing cost is negligible next to a database round trip. Native `async fn` in traits is not dyn compatible; making services generic over every port was rejected because the generics spread through every service, handler state and contracts crate.

### PostgreSQL access

- `sqlx` with `default-features = false` and features `runtime-tokio`, `postgres` and `tls-rustls` only. The defaults (`any`, `macros`, `migrate`, `json`) would break D5 (no migrations, runtime-checked SQL only). `tls-rustls` uses ring and bundled webpki roots, which the cloud Supabase pooler needs; a direct connection with a project CA supplies `sslrootcert` in the URL. Further features (`uuid`, `time`) arrive with the first table.
- `BJJ_DATABASE_URL` is required in every environment. `config::DatabaseConfig` holds it as `Secret<DatabaseUrl>`: the URL is parsed during configuration loading into `bjj_postgres::DatabaseUrl`, so opening the pool cannot fail later, and a malformed URL is reported by variable name without echoing any part of it. `BJJ_DATABASE_MAX_CONNECTIONS` defaults to 5.
- The pool is created with `connect_lazy`, so the process starts while the database is down and `/ready` reports it. `acquire_timeout` is 2 seconds (not SQLx's 30). SQLx statement logging is disabled so SQL text never reaches `tracing`; a test proves it.
- Composition starts one non-fatal connectivity probe that logs a sanitized ERROR (a fixed category such as `pool_timeout`, never the URL, host or driver text).

### Readiness (D10)

`GET /api/v1/health/ready` returns `200 {"status":"ok"}` when `SELECT 1` succeeds within 2 seconds, otherwise `503` built with `bjj_http::ProblemDetails::new(StatusCode::SERVICE_UNAVAILABLE)` (`application/problem+json`, `type: about:blank`, fixed generic detail, `instance` = `urn:uuid:<request id>` added by the M1-03 middleware). `/live` has no dependencies and is unaffected. The database handle reaches the handler as an Axum `Extension` applied in `composition.rs`. A failed probe logs one ERROR (the central middleware's 5xx line, carrying the request id) plus a WARN from the handler with the fixed failure `reason`. `Database::ping` records its duration but creates no span, and so does the startup probe: health endpoints are excluded from request tracing (M1-04), so a span would be an orphan single-span trace for every probe.

### Telemetry

| Signal | Name | Attributes |
| --- | --- | --- |
| Pool utilization | `db.client.connection.count` and `db.client.connection.max` (observable up-down counters read from the pool) | `db.client.connection.pool.name`, `db.client.connection.state` (`idle`, `used`) |
| Query duration | `db.client.operation.duration` (histogram, seconds) | `db.system.name`, `db.operation.name`, `error.type` on failure |
| Transaction failures | `bjj.db.transaction.failures` (counter) | `reason`: `begin`, `commit`, `rollback`, `rollback_only` |
| Traces | child span `db.operation` per `Database::observe` call (not for `ping`) | `db.system.name`, `db.operation.name`, `otel.name`, `otel.kind` |

Ordinary error returns that drop the owner (validation, not found) are not failures and are not counted. No SQL text, parameters or row values appear in any attribute. Acceptance criterion 5 (a database span as a child of a request span) is demonstrated by `app/tests/database_telemetry.rs`, which calls `observe` from a handler under a request span; M1-04's tracing middleware supplies the real request span. Instruments use a `Meter` passed to `Database::connect_lazy`; production passes `opentelemetry::global::meter`, so M1-04's SDK setup needs no change here, and tests pass a local in-memory provider.

### Tests

Database tests run against the Compose PostgreSQL and read `BJJ_DATABASE_URL`; without it they print a note and return (M1-10 standardises the harness and CI sets the variable). They create uniquely named test schemas and drop them; nothing is a migration.

## Alternatives considered

- Generic Unit of Work (`type Tx<'a>`, services and ports generic over it): compile-time safe but generics spread everywhere and `dyn` is impossible.
- `bjj-uow` depending on SQLx: simplest, but exposes SQLx types to application and contracts code, which `AGENTS.md` forbids.
- Closure style `uow.run(|tx| ..)`: needs a boxed future per call site and cannot express `Send` across `dyn`.
- Ambient task-local transaction: implicit, lost across `tokio::spawn`, hides "reuse a supplied context".
- A query facade hiding SQLx entirely: reimplements SQLx.
- Savepoints for participants: lets participants roll back, adds semantics nobody asked for; may be added later without changing signatures.
- No rollback-only marking: a swallowed participant error could commit partial state, and it is the only protection when a participant is cancelled mid-statement.
- Existing UoW crates (`sqlmodel-session`, `seiva-data-sqlx`, `seiva-sql-ambient-tx`): framework-bound or ambient task-local, young and single-vendor.
- `futures-core::BoxFuture` alias, hand-written `Pin<Box<dyn Future>>` signatures, or generic services for async ports: replaced by `async-trait` (see above).
- `secrecy` instead of the existing `Secret<T>`: out of scope for this slice.

## Consequences

- M2 modules write repositories against `bjj-uow` ports and `bjj-postgres` accessors, using the conventions above; `async-trait` is a workspace dependency.
- Every test fixture that builds an `AppConfig` must now supply `BJJ_DATABASE_URL`.
- `AppConfig`'s `Debug` output redacts the database URL; `config::tests` asserts this against `AppConfig` itself (the follow-up recorded in ADR-0002).
- Open items that stay open: pool tuning including `statement_timeout`, retries and circuit breakers, savepoints, the path-based infrastructure check (M1-10), whether `UowError` should grow retryable classes (serialization failure, deadlock) when a use case needs them, and a `secrecy`-based `Secret`.
- Hand-offs to later slices:
  - **M1-12 (hand-off to M2):** set `statement_timeout` and `idle_in_transaction_session_timeout` before the first business query lands. A cancelled slow statement keeps its pooled connection busy until it ends, so many of them could exhaust the 5-connection pool and make `/ready` flap. The mechanism is `PgConnectOptions::options`; the values are a policy decision.
  - **M1-09:** the default `sslmode=prefer` falls back to plaintext, so dev-cloud and production configuration must require `sslmode=require` or stricter (in the URL, or validated in config). `CONFIGURATION.md` must document `BJJ_DATABASE_MAX_CONNECTIONS` (default 5) next to `BJJ_DATABASE_URL`.
  - **M1-10:** CI must set `BJJ_DATABASE_URL` and enforce it (`REQUIRE_DB_TESTS=1`), because database tests skip with a note when it is unset.
