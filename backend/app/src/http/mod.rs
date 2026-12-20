//! HTTP surface of the composition root: the versioned API router and the middleware stack.

pub mod errors;
mod health;
pub mod layers;
pub mod v1;

use axum::Router;

use crate::config::AppConfig;

/// Router for the whole application, with the central middleware stack applied.
pub fn router(config: &AppConfig) -> Router {
    layers::stack(Router::new().nest(v1::PREFIX, v1::router()), config)
}
