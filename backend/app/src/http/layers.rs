//! The single place where the central middleware stack is assembled.

use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::{Method, StatusCode, header},
    middleware::{from_fn, map_request},
};
use bjj_http::{
    MakeUuidRequestId, REQUEST_ID_HEADER, discard_client_request_id, problem_responses,
};
use tower::ServiceBuilder;
use tower_http::{
    catch_panic::CatchPanicLayer,
    cors::{AllowOrigin, CorsLayer},
    limit::RequestBodyLimitLayer,
    request_id::{PropagateRequestIdLayer, SetRequestIdLayer},
    timeout::TimeoutLayer,
};

use super::errors;
use crate::config::{AppConfig, HttpConfig};

/// Applies the central middleware to `router`.
///
/// Layers are listed outermost first. Later slices add theirs at the marked position only, so
/// the order stays fixed (metrics sit outside panic catching and timeouts so 500 and timeout
/// responses are counted):
///
/// 1. `SetRequestId` / `PropagateRequestId`, then `problem_responses` (M1-03)
/// 2. `Trace` (M1-04)
/// 3. `HttpMetrics` (M1-04)
/// 4. `CatchPanic` (M1-03)
/// 5. `Cors` (M1-03)
/// 6. `Timeout` (M1-03)
/// 7. `BodyLimit` (M1-03)
/// 8. reserved: JWT authentication (M2); health endpoints stay exempt
///
/// `problem_responses` shares position 1 because it needs the request id and must wrap every
/// layer whose error responses it normalizes.
///
/// `config` supplies the HTTP limits and CORS origins; M1-04 takes its section from it too.
pub fn stack(router: Router, config: &AppConfig) -> Router {
    let http = &config.http;
    router.layer(
        ServiceBuilder::new()
            .layer(map_request(discard_client_request_id))
            .layer(SetRequestIdLayer::new(REQUEST_ID_HEADER, MakeUuidRequestId))
            .layer(PropagateRequestIdLayer::new(REQUEST_ID_HEADER))
            .layer(from_fn(problem_responses))
            // M1-04 inserts Trace and HttpMetrics here.
            .layer(CatchPanicLayer::custom(errors::panic_response))
            .layer(cors(http))
            .layer(TimeoutLayer::with_status_code(
                StatusCode::GATEWAY_TIMEOUT,
                http.request_timeout,
            ))
            // Axum's own 2 MiB default would otherwise cap bodies below the configured limit.
            .layer(DefaultBodyLimit::disable())
            .layer(RequestBodyLimitLayer::new(http.max_body_bytes)),
    )
}

/// Allows exactly the configured origins. With none configured no origin matches, so no CORS
/// headers are sent and browsers block cross-origin use. Never a wildcard, never credentials.
fn cors(http: &HttpConfig) -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(http.cors_allowed_origins.iter().cloned()))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers([header::CONTENT_TYPE])
        .expose_headers([REQUEST_ID_HEADER])
}
