//! Validated telemetry settings. Built by the `app` config module (the only code that reads the
//! environment) and consumed by [`crate::init`]; this crate never reads variables itself except
//! for the SDK tunables documented in the backend README.

use std::time::Duration;

/// Format of the log lines written to standard output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogFormat {
    /// Human-readable, coloured only when standard output is a terminal (dev-local).
    Pretty,
    /// One JSON object per line, never coloured (dev-cloud and production).
    Json,
}

/// Where telemetry is exported. Absent means nothing leaves the process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtlpExport {
    /// OTLP/HTTP base endpoint, for example `http://127.0.0.1:4318`. The signal paths
    /// (`/v1/traces`, `/v1/metrics`, `/v1/logs`) are appended by [`crate::init`].
    pub endpoint: String,
    pub metric_export_interval: Duration,
}

#[derive(Clone, Debug)]
pub struct TelemetryConfig {
    pub service_name: String,
    pub service_version: String,
    /// `deployment.environment.name`; always the value of `BJJ_ENV`.
    pub environment: String,
    /// Extra resource attributes (from `OTEL_RESOURCE_ATTRIBUTES`).
    pub resource_attributes: Vec<(String, String)>,
    pub log_format: LogFormat,
    /// `tracing` filter directives for console and exported logs.
    pub log_filter: String,
    /// Fraction of new traces that are sampled, `0.0..=1.0`. Metrics ignore it.
    pub sampling_ratio: f64,
    pub otlp: Option<OtlpExport>,
}
