//! Minimal structured logging for startup and shutdown. Replaced by the observability baseline
//! initialization in M1-04, which must keep these log lines.

use tracing_subscriber::{EnvFilter, fmt};

/// Filter used when configuration is invalid and no configured filter is available.
pub const FALLBACK_FILTER: &str = "info";

/// Installs the global subscriber. `filter` has already been validated by the config module;
/// an invalid one falls back to [`FALLBACK_FILTER`] instead of failing.
pub fn init(filter: &str) {
    let filter = EnvFilter::try_new(filter).unwrap_or_else(|_| EnvFilter::new(FALLBACK_FILTER));
    fmt().with_env_filter(filter).init();
}
