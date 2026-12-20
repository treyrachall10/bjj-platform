//! Process-wide telemetry setup: the `tracing` subscriber (console logs, trace export, log
//! export) and the OpenTelemetry meter provider.

use std::{
    io::IsTerminal,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use opentelemetry::{KeyValue, global, trace::TracerProvider as _};
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_otlp::{
    LogExporter, MetricExporter, Protocol, SpanExporter, WithExportConfig as _,
};
use opentelemetry_sdk::{
    Resource,
    logs::SdkLoggerProvider,
    metrics::{PeriodicReader, SdkMeterProvider},
    trace::{Sampler, SdkTracerProvider},
};
use opentelemetry_semantic_conventions::attribute::{
    DEPLOYMENT_ENVIRONMENT_NAME, SERVICE_NAME, SERVICE_VERSION,
};
use tracing_subscriber::{
    EnvFilter, Layer, Registry,
    filter::{FilterExt as _, Targets, filter_fn},
    fmt,
    layer::{Filter, SubscriberExt as _},
    util::SubscriberInitExt as _,
};

use crate::{
    config::{LogFormat, OtlpExport, TelemetryConfig},
    export_failures::{ExportFailureReporter, REPORT_TARGET, is_sdk_problem},
};

/// Used when the configured log filter is unusable and for bootstrap logging.
const FALLBACK_FILTER: &str = "info";

/// At most one warning per kind of telemetry-pipeline problem in this period.
const EXPORT_FAILURE_WARNING_INTERVAL: Duration = Duration::from_secs(30);

/// Overall time allowed for the final export of all signals at shutdown. Kept well under Cloud
/// Run's default 10 second SIGTERM grace period.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

/// Targets whose events would feed the exporters back into themselves: the OTLP HTTP client's
/// own logs must never become telemetry, or an unreachable Collector would generate traffic
/// about its own failures.
const EXPORT_FEEDBACK_TARGETS: &str =
    "opentelemetry=off,hyper=off,hyper_util=off,h2=off,reqwest=off,rustls=off";

type BoxedLayer = Box<dyn Layer<Registry> + Send + Sync>;

#[derive(Debug, thiserror::Error)]
pub enum InitError {
    #[error("cannot build the {signal} exporter: {source}")]
    Exporter {
        signal: &'static str,
        #[source]
        source: opentelemetry_otlp::ExporterBuildError,
    },
    #[error("a global tracing subscriber is already installed")]
    SubscriberAlreadyInstalled(#[source] tracing_subscriber::util::TryInitError),
}

/// Keeps telemetry running. Dropping it flushes whatever is still queued (all signals together
/// within `SHUTDOWN_TIMEOUT`) and stops the exporters; hold it until the process is about to exit.
#[must_use = "dropping the guard immediately stops telemetry export"]
pub struct TelemetryGuard {
    tracer_provider: Option<SdkTracerProvider>,
    meter_provider: Option<SdkMeterProvider>,
    logger_provider: Option<SdkLoggerProvider>,
}

impl Drop for TelemetryGuard {
    fn drop(&mut self) {
        let exporting = self.tracer_provider.is_some();
        if exporting {
            tracing::info!("flushing telemetry");
        }
        let (done_tx, done_rx) = mpsc::channel();
        let mut pending = 0;
        let mut shut_down = |shutdown: Box<dyn FnOnce() + Send>| {
            let done_tx = done_tx.clone();
            let spawned = thread::Builder::new()
                .name("telemetry-shutdown".to_owned())
                .spawn(move || {
                    shutdown();
                    let _ = done_tx.send(());
                });
            pending += usize::from(spawned.is_ok());
        };
        // The providers flush concurrently on their own threads and the guard waits for all of
        // them under one deadline. The SDK cannot be relied on for this: the metrics reader
        // ignores the timeout it is given and waits up to 5 seconds. A flush that misses the
        // deadline is abandoned; the process is about to exit.
        if let Some(provider) = self.logger_provider.take() {
            shut_down(Box::new(move || {
                let _ = provider.shutdown_with_timeout(SHUTDOWN_TIMEOUT);
            }));
        }
        if let Some(provider) = self.tracer_provider.take() {
            shut_down(Box::new(move || {
                let _ = provider.shutdown_with_timeout(SHUTDOWN_TIMEOUT);
            }));
        }
        if let Some(provider) = self.meter_provider.take() {
            shut_down(Box::new(move || {
                let _ = provider.shutdown_with_timeout(SHUTDOWN_TIMEOUT);
            }));
        }
        let deadline = Instant::now() + SHUTDOWN_TIMEOUT;
        for _ in 0..pending {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if done_rx.recv_timeout(remaining).is_err() {
                break;
            }
        }
    }
}

/// Installs the global `tracing` subscriber and, when export is configured, the OpenTelemetry
/// meter provider. Must be called once, from inside the Tokio runtime or outside it, before
/// the first request is served.
pub fn init(config: &TelemetryConfig) -> Result<TelemetryGuard, InitError> {
    let mut layers: Vec<BoxedLayer> = vec![console_layer(config)];
    if config.otlp.is_some() {
        layers.push(Box::new(ExportFailureReporter::new(
            EXPORT_FAILURE_WARNING_INTERVAL,
        )));
    }
    let mut guard = TelemetryGuard {
        tracer_provider: None,
        meter_provider: None,
        logger_provider: None,
    };

    if let Some(export) = &config.otlp {
        let resource = resource(config);

        let tracer_provider = tracer_provider(export, config.sampling_ratio, &resource)?;
        layers.push(
            tracing_opentelemetry::layer()
                .with_location(false)
                .with_threads(false)
                .with_tracked_inactivity(false)
                .with_tracer(tracer_provider.tracer(crate::INSTRUMENTATION_SCOPE))
                .with_filter(trace_filter())
                .boxed(),
        );

        let logger_provider = logger_provider(export, &resource)?;
        layers.push(
            OpenTelemetryTracingBridge::new(&logger_provider)
                .with_filter(bridge_filter(&config.log_filter))
                .boxed(),
        );

        let meter_provider = meter_provider(export, &resource)?;
        global::set_meter_provider(meter_provider.clone());

        guard.tracer_provider = Some(tracer_provider);
        guard.logger_provider = Some(logger_provider);
        guard.meter_provider = Some(meter_provider);
    }

    Registry::default()
        .with(layers)
        .try_init()
        .map_err(InitError::SubscriberAlreadyInstalled)?;
    Ok(guard)
}

/// Console-only JSON logging for failures before configuration is available (invalid
/// environment). Idempotent: does nothing when a subscriber is already installed.
pub fn init_bootstrap_logging() {
    let _ = Registry::default()
        .with(json_console(EnvFilter::new(FALLBACK_FILTER)))
        .try_init();
}

fn console_layer(config: &TelemetryConfig) -> BoxedLayer {
    // The SDK's own problem reports reach the console as rate-limited warnings instead.
    let exporting = config.otlp.is_some();
    let filter = log_filter(&config.log_filter).and(filter_fn(move |metadata| {
        !(exporting && is_sdk_problem(metadata.target(), *metadata.level()))
    }));
    match config.log_format {
        LogFormat::Json => json_console(filter),
        LogFormat::Pretty => fmt::layer()
            .with_ansi(std::io::stdout().is_terminal())
            .with_filter(filter)
            .boxed(),
    }
}

fn json_console<F>(filter: F) -> BoxedLayer
where
    F: Filter<Registry> + Send + Sync + 'static,
{
    fmt::layer()
        .json()
        .flatten_event(true)
        .with_span_list(false)
        .with_ansi(false)
        .with_filter(filter)
        .boxed()
}

fn log_filter(directives: &str) -> EnvFilter {
    EnvFilter::try_new(directives).unwrap_or_else(|_| EnvFilter::new(FALLBACK_FILTER))
}

/// Spans are exported at INFO and above regardless of the log filter, so lowering the log
/// level cannot silently remove traces; sampling controls trace volume instead.
fn trace_filter() -> Targets {
    Targets::new().with_default(tracing::Level::INFO)
}

fn bridge_filter(directives: &str) -> EnvFilter {
    let report_off = format!("{REPORT_TARGET}=off");
    EXPORT_FEEDBACK_TARGETS
        .split(',')
        .chain(std::iter::once(report_off.as_str()))
        .filter_map(|directive| directive.parse().ok())
        .fold(log_filter(directives), EnvFilter::add_directive)
}

fn resource(config: &TelemetryConfig) -> Resource {
    Resource::builder_empty()
        .with_attributes(
            config
                .resource_attributes
                .iter()
                .map(|(key, value)| KeyValue::new(key.clone(), value.clone())),
        )
        .with_attributes([
            KeyValue::new(SERVICE_NAME, config.service_name.clone()),
            KeyValue::new(SERVICE_VERSION, config.service_version.clone()),
            KeyValue::new(DEPLOYMENT_ENVIRONMENT_NAME, config.environment.clone()),
        ])
        .build()
}

/// Head sampling: honour a sampled parent, otherwise sample the configured fraction of traces.
pub fn sampler(ratio: f64) -> Sampler {
    Sampler::ParentBased(Box::new(Sampler::TraceIdRatioBased(ratio)))
}

fn signal_endpoint(export: &OtlpExport, path: &str) -> String {
    format!("{}/{path}", export.endpoint.trim_end_matches('/'))
}

fn tracer_provider(
    export: &OtlpExport,
    ratio: f64,
    resource: &Resource,
) -> Result<SdkTracerProvider, InitError> {
    let exporter = SpanExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .with_endpoint(signal_endpoint(export, "v1/traces"))
        .build()
        .map_err(|source| InitError::Exporter {
            signal: "trace",
            source,
        })?;
    Ok(SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_sampler(sampler(ratio))
        .with_resource(resource.clone())
        .build())
}

fn logger_provider(
    export: &OtlpExport,
    resource: &Resource,
) -> Result<SdkLoggerProvider, InitError> {
    let exporter = LogExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .with_endpoint(signal_endpoint(export, "v1/logs"))
        .build()
        .map_err(|source| InitError::Exporter {
            signal: "log",
            source,
        })?;
    Ok(SdkLoggerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(resource.clone())
        .build())
}

fn meter_provider(export: &OtlpExport, resource: &Resource) -> Result<SdkMeterProvider, InitError> {
    let exporter = MetricExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .with_endpoint(signal_endpoint(export, "v1/metrics"))
        .build()
        .map_err(|source| InitError::Exporter {
            signal: "metric",
            source,
        })?;
    let reader = PeriodicReader::builder(exporter)
        .with_interval(export.metric_export_interval)
        .build();
    Ok(SdkMeterProvider::builder()
        .with_reader(reader)
        .with_resource(resource.clone())
        .build())
}

#[cfg(test)]
mod tests {
    use opentelemetry::trace::{SpanKind, TraceId};
    use opentelemetry_sdk::trace::{SamplingDecision, ShouldSample as _};

    use super::sampler;

    fn decide(ratio: f64, trace_id: u128) -> SamplingDecision {
        sampler(ratio)
            .should_sample(
                None,
                TraceId::from(trace_id),
                "test",
                &SpanKind::Server,
                &[],
                &[],
            )
            .decision
    }

    fn sampled(ratio: f64, trace_id: u128) -> bool {
        decide(ratio, trace_id) == SamplingDecision::RecordAndSample
    }

    /// Spread-out trace ids from a fixed mixing function, so the statistics below are the same
    /// on every run.
    fn trace_ids(count: u64) -> impl Iterator<Item = u128> {
        (1..=count).map(|n| {
            let mix = |x: u64| {
                let x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                let x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                x ^ (x >> 31)
            };
            (u128::from(mix(n)) << 64) | u128::from(mix(n.wrapping_add(0x9e37_79b9_7f4a_7c15)))
        })
    }

    fn sampled_fraction(ratio: f64) -> f64 {
        let total = 20_000_u32;
        let hits = trace_ids(u64::from(total))
            .filter(|id| sampled(ratio, *id))
            .count();
        f64::from(u32::try_from(hits).unwrap()) / f64::from(total)
    }

    #[test]
    fn ratio_one_samples_everything_and_zero_nothing() {
        assert!(trace_ids(1000).all(|id| sampled(1.0, id)));
        assert!(trace_ids(1000).all(|id| !sampled(0.0, id)));
    }

    #[test]
    fn ratio_is_applied_to_the_trace_id_deterministically() {
        assert!(
            sampled(0.2, 1),
            "a trace id near zero is below any positive threshold"
        );
        assert!(
            !sampled(0.2, u128::MAX),
            "the largest trace id is above a ratio below one"
        );
        let id = trace_ids(1).next().unwrap();
        assert_eq!(sampled(0.2, id), sampled(0.2, id));
    }

    #[test]
    fn a_ratio_of_one_fifth_samples_about_one_fifth_of_traces() {
        let fraction = sampled_fraction(0.2);

        assert!((0.19..0.21).contains(&fraction), "{fraction}");
    }

    #[test]
    fn ratios_are_monotonic() {
        assert!(sampled_fraction(0.05) < sampled_fraction(0.2));
        assert!(sampled_fraction(0.2) < sampled_fraction(0.8));
    }
}
