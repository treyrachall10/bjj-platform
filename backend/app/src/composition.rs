//! Composition root: the only place that constructs shared resources, services and state and
//! wires them into the router. Later slices add their resources here.

use axum::Router;

use crate::{config::AppConfig, http};

/// Builds the fully wired application router.
///
/// `config` is not read yet; middleware (M1-03), telemetry (M1-04) and the database pool (M1-05)
/// are configured from it.
pub fn compose(_config: &AppConfig) -> Router {
    http::router()
}
