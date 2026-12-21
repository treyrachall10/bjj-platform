//! The connection pool and the readiness ping.

use std::{
    net::IpAddr,
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
    time::Duration,
};

use opentelemetry::metrics::Meter;
use sqlx::{
    ConnectOptions, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use url::Url;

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

    /// Host SQLx will use after applying URL authority and `host` query overrides.
    pub fn host(&self) -> &str {
        self.options.get_host()
    }

    /// Address SQLx will connect to when `hostaddr` (URL or `PGHOSTADDR`) is set.
    ///
    /// `PgConnectOptions` has no public hostaddr getter. The rebuilt URL includes the
    /// effective value; only that address is returned, never the URL or password.
    pub fn hostaddr(&self) -> Option<std::net::IpAddr> {
        self.options
            .to_url_lossy()
            .query_pairs()
            .find(|(key, _)| key == "hostaddr")
            .and_then(|(_, value)| value.parse().ok())
    }

    /// Unix-socket directory, if SQLx will connect through a socket rather than TCP.
    ///
    /// SQLx also treats a host that starts with `/` as a socket even when this is `None`.
    pub fn socket(&self) -> Option<&std::path::Path> {
        self.options
            .get_socket()
            .map(std::path::PathBuf::as_path)
            .or_else(|| {
                self.host()
                    .starts_with('/')
                    .then_some(std::path::Path::new(self.host()))
            })
    }

    /// True when the final SQLx SSL mode refuses a plaintext fallback.
    pub fn ssl_mode_requires_tls(&self) -> bool {
        matches!(
            self.options.get_ssl_mode(),
            sqlx::postgres::PgSslMode::Require
                | sqlx::postgres::PgSslMode::VerifyCa
                | sqlx::postgres::PgSslMode::VerifyFull
        )
    }

    /// Connection SQLx 0.9.1 opens from the URL alone, ignoring `PGHOST` and `PGHOSTADDR`.
    pub fn url_only_target(url: &str) -> Result<SqlxTarget, InvalidDatabaseUrl> {
        sqlx_target(url, None, None)
    }

    /// Connection SQLx 0.9.1 opens from the URL plus the given process `PGHOST` / `PGHOSTADDR`.
    ///
    /// SQLx applies only the exact query keys `host` and `hostaddr`. Other casings are ignored,
    /// so a process value still fills those fields.
    pub fn target_with_pg_env(
        url: &str,
        pghost: Option<&str>,
        pghostaddr: Option<&str>,
    ) -> Result<SqlxTarget, InvalidDatabaseUrl> {
        sqlx_target(url, pghost, pghostaddr)
    }
}

/// Host, unix socket, and `hostaddr` SQLx will use for one connection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SqlxTarget {
    host: String,
    socket: Option<PathBuf>,
    hostaddr: Option<IpAddr>,
}

impl SqlxTarget {
    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn socket(&self) -> Option<&Path> {
        self.socket.as_deref().or_else(|| {
            self.host
                .starts_with('/')
                .then_some(Path::new(self.host.as_str()))
        })
    }

    pub fn hostaddr(&self) -> Option<IpAddr> {
        self.hostaddr
    }
}

/// Mirrors SQLx 0.9.1 `parse_from_url` host handling, with the process `PGHOST` /
/// `PGHOSTADDR` supplied by the caller so configuration tests do not depend on the
/// ambient process environment.
fn sqlx_target(
    raw: &str,
    pghost: Option<&str>,
    pghostaddr: Option<&str>,
) -> Result<SqlxTarget, InvalidDatabaseUrl> {
    // Reject URLs SQLx itself would reject. The parsed options are not reused: `from_str`
    // reads the ambient process environment, which configuration tests do not set.
    let _ = PgConnectOptions::from_str(raw).map_err(|_| InvalidDatabaseUrl)?;
    let parsed = Url::parse(raw).map_err(|_| InvalidDatabaseUrl)?;

    let port = PgConnectOptions::new_without_pgpass().get_port();
    let mut host = pghost
        .map(str::to_owned)
        .unwrap_or_else(|| sqlx_default_host(port));
    let mut socket = None;
    // SQLx ignores a process `PGHOSTADDR` that is not an IP address.
    let mut hostaddr = pghostaddr.and_then(|value| value.parse().ok());

    if let Some(authority_host) = parsed.host_str() {
        let decoded = percent_decode(authority_host)?;
        if decoded.starts_with('/') {
            socket = Some(PathBuf::from(decoded));
        } else {
            host = authority_host.to_owned();
        }
    }

    for (key, value) in parsed.query_pairs() {
        match key.as_ref() {
            "host" => {
                if value.starts_with('/') {
                    socket = Some(PathBuf::from(value.as_ref()));
                } else {
                    host = value.into_owned();
                }
            }
            "hostaddr" => {
                hostaddr = Some(value.parse().map_err(|_| InvalidDatabaseUrl)?);
            }
            _ => {}
        }
    }

    Ok(SqlxTarget {
        host,
        socket,
        hostaddr,
    })
}

/// Same fallback order as SQLx 0.9.1 `default_host`.
fn sqlx_default_host(port: u16) -> String {
    let socket = format!(".s.PGSQL.{port}");
    for candidate in ["/var/run/postgresql", "/private/tmp", "/tmp"] {
        if Path::new(candidate).join(&socket).exists() {
            return candidate.to_owned();
        }
    }
    "localhost".to_owned()
}

fn percent_decode(value: &str) -> Result<String, InvalidDatabaseUrl> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = bytes.get(index + 1..index + 3).ok_or(InvalidDatabaseUrl)?;
            let text = std::str::from_utf8(hex).map_err(|_| InvalidDatabaseUrl)?;
            let byte = u8::from_str_radix(text, 16).map_err(|_| InvalidDatabaseUrl)?;
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).map_err(|_| InvalidDatabaseUrl)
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
