use std::time::Instant;

use axum::{
    Router,
    extract::{Request, State},
    middleware::{self, Next},
    response::Response,
};
use opentelemetry::{
    KeyValue,
    metrics::{Histogram, Meter},
};
use opentelemetry_semantic_conventions::{
    attribute::{HTTP_REQUEST_METHOD, HTTP_RESPONSE_STATUS_CODE, HTTP_ROUTE},
    metric::HTTP_SERVER_REQUEST_DURATION,
};

use super::{UNMATCHED_ROUTE, matched_route, method_label};

/// Bucket boundaries in seconds, 1 ms to 10 s. The OpenTelemetry defaults (0, 5, 10, 25, ...)
/// are meant for milliseconds and would make every percentile of a seconds histogram read
/// as the first or last bucket.
const DURATION_BUCKETS: [f64; 16] = [
    0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0,
];

/// Records `http.server.request.duration` for every request, which also gives request count
/// and error rate. Metrics are independent of trace sampling.
///
/// Attributes are exactly `http.request.method`, `http.route` (template or `unmatched`) and
/// `http.response.status_code`: all three have a small, bounded set of values.
///
/// The duration covers handling until the response head is produced; streaming the body is not
/// included. A request whose client disconnects before the response is not recorded.
pub fn metrics(router: Router, meter: &Meter) -> Router {
    let histogram = meter
        .f64_histogram(HTTP_SERVER_REQUEST_DURATION)
        .with_unit("s")
        .with_description("Duration of HTTP server requests")
        .with_boundaries(DURATION_BUCKETS.to_vec())
        .build();
    router.layer(middleware::from_fn_with_state(histogram, record))
}

async fn record(State(histogram): State<Histogram<f64>>, request: Request, next: Next) -> Response {
    let start = Instant::now();
    let method = method_label(request.method());
    let route = matched_route(request.extensions())
        .unwrap_or(UNMATCHED_ROUTE)
        .to_owned();

    let response = next.run(request).await;

    histogram.record(
        start.elapsed().as_secs_f64(),
        &[
            KeyValue::new(HTTP_REQUEST_METHOD, method),
            KeyValue::new(HTTP_ROUTE, route),
            KeyValue::new(
                HTTP_RESPONSE_STATUS_CODE,
                i64::from(response.status().as_u16()),
            ),
        ],
    );
    response
}
