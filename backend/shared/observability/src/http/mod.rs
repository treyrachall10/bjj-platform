//! Central HTTP telemetry middleware, applied once in the application's middleware stack.
//!
//! Both layers read the route template that Axum recorded for the request, so they must be
//! applied with [`axum::Router::layer`] (inside routing), never as an outer wrapper.

mod metrics;
#[cfg(test)]
mod tests;
mod trace;

use axum::{extract::MatchedPath, http::Method};

pub use metrics::metrics;
pub use trace::trace;

/// Route label for requests that matched no route (404s, scanners). Using the raw path instead
/// would make the label unbounded.
const UNMATCHED_ROUTE: &str = "unmatched";

/// The route template (`/api/v1/things/{id}`) the router matched, if any.
fn matched_route(extensions: &axum::http::Extensions) -> Option<&str> {
    extensions.get::<MatchedPath>().map(MatchedPath::as_str)
}

/// The request method, or `_OTHER` for anything outside the standard set, so a client cannot
/// create new label values by inventing methods.
fn method_label(method: &Method) -> &'static str {
    [
        Method::GET,
        Method::HEAD,
        Method::POST,
        Method::PUT,
        Method::DELETE,
        Method::CONNECT,
        Method::OPTIONS,
        Method::TRACE,
        Method::PATCH,
    ]
    .iter()
    .find(|known| *known == method)
    .map_or("_OTHER", |known| known.as_str())
}
