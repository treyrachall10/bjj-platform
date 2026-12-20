//! Composition root: the only place that constructs shared resources, services and state and
//! wires them into the router. Later slices add their resources here.

use axum::Router;

use crate::{config::AppConfig, http};

/// Builds the fully wired application router.
///
/// `config` reaches the router and the middleware stack unchanged; M1-03 (middleware), M1-04
/// (telemetry) and M1-05 (database) read their sections from it.
pub fn compose(config: &AppConfig) -> Router {
    http::router(config)
}
