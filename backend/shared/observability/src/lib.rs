//! Provider-independent telemetry for the backend: one [`init`] call sets up logs, traces and
//! metrics over OTLP/HTTP, and the [`http`] module holds the central request middleware.
//!
//! Nothing here depends on a particular backend (Grafana or otherwise); the destination is the
//! OTLP endpoint in the configuration.

mod config;
mod export_failures;
pub mod http;
mod init;

pub use config::{LogFormat, OtlpExport, TelemetryConfig};
/// Exposed for the integration test of the rate limiter; not part of the intended API.
#[doc(hidden)]
pub fn export_failure_reporter<S: tracing::Subscriber>(
    window: std::time::Duration,
) -> impl tracing_subscriber::Layer<S> {
    export_failures::ExportFailureReporter::new(window)
}

pub use init::{InitError, TelemetryGuard, init, init_bootstrap_logging, sampler};

/// Instrumentation scope name for spans and metrics created by this crate.
pub(crate) const INSTRUMENTATION_SCOPE: &str = "bjj-backend";

/// The meter for metrics created by this application. Instruments obtained from it report
/// through whatever meter provider [`init`] installed (none when export is disabled).
pub fn meter() -> opentelemetry::metrics::Meter {
    opentelemetry::global::meter(INSTRUMENTATION_SCOPE)
}
