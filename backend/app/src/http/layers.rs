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
/// 4. `CatchPanic` (M1-03)
/// 5. `Cors` (M1-03)
/// 6. `Timeout` (M1-03)
/// 7. `BodyLimit` (M1-03)
/// 8. reserved: JWT authentication (M2); health endpoints stay exempt
///
/// `config` is not read yet; M1-03 and M1-04 take their sections from it.
pub fn stack(router: Router, _config: &AppConfig) -> Router {
    router
}
