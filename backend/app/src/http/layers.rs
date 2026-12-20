//! The single place where the central middleware stack is assembled.

use axum::Router;

use crate::config::AppConfig;

/// Applies the central middleware to `router`.
///
/// Layers are listed outermost first. Later slices add theirs at the marked position only, so
/// the order stays fixed (metrics sit outside panic catching and timeouts so 500 and timeout
/// responses are counted):
///
/// 1. `SetRequestId` / `PropagateRequestId` (M1-03)
/// 2. `Trace` (M1-04)
/// 3. `HttpMetrics` (M1-04)
/// 4. `problem_responses` (M1-03)
/// 5. `CatchPanic` (M1-03)
/// 6. `Cors` (M1-03)
/// 7. `Timeout` (M1-03)
/// 8. `BodyLimit` (M1-03)
/// 9. reserved: JWT authentication (M2); health endpoints stay exempt
///
/// `config` is not read yet; M1-03 takes its section from it. The telemetry layers need none:
/// they use the globally installed telemetry providers.
pub fn stack(router: Router, _config: &AppConfig) -> Router {
    // Layers wrap what was applied before them, so they are applied innermost first: M1-03's
    // layers (`problem_responses` to `BodyLimit`) belong above this line, and its request-id
    // layer (1) goes below the trace layer.
    let router = bjj_observability::http::metrics(router, &bjj_observability::meter());
    // Health probes are counted in metrics but excluded from traces.
    bjj_observability::http::trace(router, vec![format!("{}/health/", super::v1::PREFIX)])
}
