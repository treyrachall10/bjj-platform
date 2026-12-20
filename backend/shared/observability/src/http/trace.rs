use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    http::{Request, Response},
};
use tower_http::trace::TraceLayer;
use tracing::{Span, debug, field};

use super::{matched_route, method_label};

/// Header carrying the request id (set by the request-id middleware that runs before this one).
const REQUEST_ID_HEADER: &str = "x-request-id";
const MAX_REQUEST_ID_LEN: usize = 64;

/// Opens one span per request, named from the route template, and records the response status.
///
/// The span carries the method, the route template, the status and the request id; never
/// headers, query strings or bodies. Requests whose route starts with one of
/// `excluded_route_prefixes` (health probes) get no span.
///
/// Every completed request is logged at DEBUG. Server errors are not logged here: the problem
/// responses middleware (`bjj-http`) already logs each one at ERROR inside this span, and the
/// span itself is marked as an error.
pub fn trace(router: Router, excluded_route_prefixes: Vec<String>) -> Router {
    let excluded: Arc<[String]> = excluded_route_prefixes.into();
    router.layer(
        TraceLayer::new_for_http()
            .make_span_with(move |request: &Request<Body>| make_span(request, &excluded))
            .on_request(())
            .on_eos(())
            .on_failure(())
            .on_response(on_response),
    )
}

fn make_span(request: &Request<Body>, excluded: &[String]) -> Span {
    let route = matched_route(request.extensions());
    if route.is_some_and(|route| excluded.iter().any(|prefix| route.starts_with(prefix))) {
        return Span::none();
    }
    let method = method_label(request.method());
    let name = match route {
        Some(route) => format!("{method} {route}"),
        None => method.to_owned(),
    };
    let request_id = request
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|id| is_plausible_request_id(id));

    tracing::info_span!(
        "http.request",
        otel.name = %name,
        otel.kind = "server",
        otel.status_code = field::Empty,
        http.request.method = method,
        http.route = route.unwrap_or("unmatched"),
        http.response.status_code = field::Empty,
        request.id = request_id,
    )
}

/// Guards the span against an untrusted header until the request-id middleware validates it.
fn is_plausible_request_id(id: &str) -> bool {
    id.len() <= MAX_REQUEST_ID_LEN && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn on_response(response: &Response<Body>, latency: Duration, span: &Span) {
    let status = response.status();
    // Recorded as i64: u64 values reach the exporter as strings, but semconv wants an int.
    span.record("http.response.status_code", i64::from(status.as_u16()));
    if status.is_server_error() {
        span.record("otel.status_code", "ERROR");
    }
    debug!(
        status = status.as_u16(),
        latency_ms = u64::try_from(latency.as_millis()).unwrap_or(u64::MAX),
        "request completed"
    );
}
