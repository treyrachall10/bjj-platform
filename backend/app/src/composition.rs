//! Composition root: the only place that constructs shared resources, services and state and
//! wires them into the router. Later slices add their resources here.

use axum::{Extension, Router};
use bjj_postgres::Database;
use tracing::{error, info};

use crate::{config::AppConfig, http};

/// Builds the fully wired application router. Must run inside a Tokio runtime.
///
/// `config` reaches the router and the middleware stack unchanged; M1-03 (middleware), M1-04
/// (telemetry) and M1-05 (database) read their sections from it.
pub fn compose(config: &AppConfig) -> Router {
    let database = Database::connect_lazy(
        config.database.url.expose(),
        config.database.max_connections,
        &opentelemetry::global::meter("bjj-postgres"),
    );
    tokio::spawn(probe_database(database.clone()));

    // Outermost, so every handler and middleware can extract the shared resources.
    http::router(config).layer(Extension(database))
}

/// One non-fatal connectivity check at startup, so a bad deployment shows in the logs even before
/// the first readiness probe. The process keeps running either way; `/ready` reports the state.
async fn probe_database(database: Database) {
    match database.ping().await {
        Ok(()) => info!("database reachable"),
        Err(unavailable) => error!(
            reason = unavailable.reason(),
            "database unreachable at startup; readiness reports 503 until it recovers"
        ),
    }
}
