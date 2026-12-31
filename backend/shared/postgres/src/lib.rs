//! PostgreSQL access for the backend: the connection pool, the readiness ping, the SQLx
//! implementation of the Unit of Work and the database telemetry.
//!
//! This is the only shared crate that knows SQLx. Application code names `bjj-uow` types only;
//! repository implementations (infrastructure) use [`connection`] to reach the connection inside
//! a transaction context and [`Database::pool`] for reads.
//!
//! # Conventions for repository implementations
//!
//! - **Reads** that need no transaction use [`Database::pool`] and take no `Transaction`. Only
//!   writes, or reads that must see the caller's uncommitted writes, take a `&mut Transaction`
//!   and use [`connection`].
//! - **Schema-qualify every table** (`gym.members`). Never rely on, or change, `search_path` on a
//!   pooled connection: a participating module runs on another module's connection, and a
//!   session-level `SET` would leak to the next user of the pool. `SET LOCAL` is acceptable only
//!   inside a transaction.
//! - Wrap statements in [`Database::observe`] so each one gets a child span and a duration
//!   measurement. (`Database::ping` records the duration only: probes run outside any request
//!   trace, so a span would be an orphan root.) Operation names are fixed strings chosen by the developer (bounded
//!   cardinality); never put SQL text, parameters or row values in them.

mod database;
mod telemetry;
mod uow;

pub use database::{Database, DatabaseUnavailable, DatabaseUrl, InvalidDatabaseUrl, SqlxTarget};
pub use uow::{PostgresUnitOfWork, connection};
