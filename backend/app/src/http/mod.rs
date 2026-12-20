//! HTTP surface of the composition root: the versioned API router and the middleware stack.

mod health;
pub mod layers;
pub mod v1;

use axum::Router;

/// Router for the whole application, with the central middleware stack applied.
pub fn router() -> Router {
    layers::stack(Router::new().nest(v1::PREFIX, v1::router()))
}
