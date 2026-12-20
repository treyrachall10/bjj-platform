//! The connection pool and the readiness ping.

use std::{str::FromStr, sync::Arc, time::Duration};

use opentelemetry::metrics::Meter;
use sqlx::{
    ConnectOptions, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};

use crate::telemetry::Instruments;

/// How long a caller waits for a free connection. Deliberately far below sqlx's 30 s default so
/// an unreachable database fails requests quickly instead of piling them up.
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(2);
/// Upper bound for the readiness ping, including connecting.
const PING_TIMEOUT: Duration = Duration::from_secs(2);

/// The configured database URL could not be parsed. Carries nothing from the URL, because the
/// URL contains the password.
#[derive(Debug, thiserror::Error)]
#[error("database URL is invalid")]
pub struct InvalidDatabaseUrl;

/// The database could not be reached or did not answer in time. `reason` is a coarse fixed
/// category that is safe to log; it never contains host names, user names or driver text.
#[derive(Debug, thiserror::Error)]
#[error("database unavailable")]
pub struct DatabaseUnavailable {
    reason: &'static str,
}

impl DatabaseUnavailable {
    pub(crate) fn new(reason: &'static str) -> Self {
        Self { reason }
    }

    pub(crate) fn from_sqlx(error: &sqlx::Error) -> Self {
        Self::new(match error {
            sqlx::Error::PoolTimedOut => "pool_timeout",
            sqlx::Error::Io(_) => "io",
            sqlx::Error::Tls(_) => "tls",
            sqlx::Error::Database(_) => "database_error",
            _ => "error",
        })
    }

    pub fn reason(&self) -> &'static str {
        self.reason
    }
}

/// A parsed PostgreSQL connection URL. Parsing at configuration time means opening the pool
/// cannot fail later. `Debug` is redacted because the URL carries the password.
#[derive(Clone)]
pub struct DatabaseUrl {
    options: PgConnectOptions,
}

impl DatabaseUrl {
    pub fn parse(url: &str) -> Result<Self, InvalidDatabaseUrl> {
        let options = PgConnectOptions::from_str(url)
            .map_err(|_| InvalidDatabaseUrl)?
            // SQLx logs statement text through `tracing`; switch that off so SQL never reaches
            // telemetry.
            .disable_statement_logging();
        Ok(Self { options })
    }
}

impl std::fmt::Debug for DatabaseUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DatabaseUrl(<redacted>)")
    }
}

/// Handle to the PostgreSQL pool. Cheap to clone.
#[derive(Clone)]
pub struct Database {
    pool: PgPool,
    instruments: Arc<Instruments>,
}

impl Database {
    /// Creates the pool without connecting, so the process starts while the database is down and
    /// readiness reports it. Must be called inside a Tokio runtime.
    ///
    /// Metrics are created on `meter`; production passes the global meter, tests a local one.
    pub fn connect_lazy(url: &DatabaseUrl, max_connections: u32, meter: &Meter) -> Self {
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(ACQUIRE_TIMEOUT)
            .connect_lazy_with(url.options.clone());
        let instruments = Arc::new(Instruments::new(meter, &pool));
        Self { pool, instruments }
    }

    /// The pool, for read-only repository methods that need no transaction.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Runs one database operation inside a child span and records its duration. See the crate
    /// docs for what `operation` may contain.
    pub async fn observe<T, E>(
        &self,
        operation: &'static str,
        future: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        self.instruments.observe(operation, future).await
    }

    /// Readiness check: `SELECT 1` bounded by a short timeout. Its duration is recorded as a
    /// metric but it creates no span: probes run outside any request trace, so a span would be an
    /// orphan single-span trace per probe.
    pub async fn ping(&self) -> Result<(), DatabaseUnavailable> {
        let ping = self.instruments.timed("ping", async {
            tokio::time::timeout(PING_TIMEOUT, sqlx::query("SELECT 1").execute(&self.pool))
                .await
                .map_err(|_| DatabaseUnavailable::new("timeout"))?
                .map(|_| ())
                .map_err(|error| DatabaseUnavailable::from_sqlx(&error))
        });
        ping.await
    }

    pub(crate) fn instruments(&self) -> &Arc<Instruments> {
        &self.instruments
    }
}

impl std::fmt::Debug for Database {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Database").finish_non_exhaustive()
    }
}
