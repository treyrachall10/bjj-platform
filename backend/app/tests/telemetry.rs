#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers are not `#[test]` fns

//! End to end: the real binary exporting to a fake OTLP/HTTP receiver.

mod support;

use std::time::{Duration, Instant};

use opentelemetry_proto::tonic::{
    common::v1::{KeyValue, any_value::Value},
    metrics::v1::metric::Data,
};
use support::{Backend, Receiver};

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(15);

/// Environment for a dev-local backend exporting to `endpoint`. The metric interval is an hour,
/// so metrics can only arrive through the flush at shutdown; batches are sent quickly.
fn exporting_env(endpoint: &str, sampler_arg: &'static str) -> Vec<(String, String)> {
    [
        ("BJJ_ENV", "dev-local"),
        ("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint),
        ("OTEL_EXPORTER_OTLP_PROTOCOL", "http/protobuf"),
        ("OTEL_TRACES_SAMPLER_ARG", sampler_arg),
        ("OTEL_METRIC_EXPORT_INTERVAL", "3600000"),
        ("OTEL_BSP_SCHEDULE_DELAY", "100"),
        ("OTEL_BLRP_SCHEDULE_DELAY", "100"),
    ]
    .iter()
    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
    .collect()
}

fn start(env: &[(String, String)]) -> Backend {
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    Backend::start(&env)
}

fn string_attribute(attributes: &[KeyValue], key: &str) -> Option<String> {
    attributes.iter().find(|kv| kv.key == key).and_then(|kv| {
        match kv.value.as_ref()?.value.as_ref()? {
            Value::StringValue(text) => Some(text.clone()),
            Value::IntValue(number) => Some(number.to_string()),
            _ => None,
        }
    })
}

struct Histogram {
    unit: String,
    bounds: Vec<f64>,
    points: Vec<(Vec<KeyValue>, u64)>,
}

fn request_histogram(receiver: &Receiver) -> Option<Histogram> {
    receiver
        .metric_requests()
        .into_iter()
        .flat_map(|request| request.resource_metrics)
        .flat_map(|resource| resource.scope_metrics)
        .flat_map(|scope| scope.metrics)
        .find(|metric| metric.name == "http.server.request.duration")
        .and_then(|metric| match metric.data? {
            Data::Histogram(histogram) => Some(Histogram {
                unit: metric.unit,
                bounds: histogram
                    .data_points
                    .first()
                    .map(|point| point.explicit_bounds.clone())
                    .unwrap_or_default(),
                points: histogram
                    .data_points
                    .into_iter()
                    .map(|point| (point.attributes, point.count))
                    .collect(),
            }),
            _ => None,
        })
}

fn assert_clean_exit(backend: Backend) -> Vec<String> {
    backend.signal("TERM");
    let (status, output) = backend.wait(SHUTDOWN_TIMEOUT);
    assert!(status.success(), "{status:?}\n{output:#?}");
    output
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_request_yields_a_metric_a_log_record_and_a_trace_that_correlate() {
    let (receiver, endpoint) = Receiver::start().await;
    let backend = start(&exporting_env(&endpoint, "1.0"));

    backend.get("/api/v1/health/live").await;
    let missing = backend
        .get_with(
            "/api/v1/missing/1234?token=query-secret",
            "Authorization: Bearer header-secret.jwt\r\nCookie: session=cookie-secret\r\n",
        )
        .await;
    assert!(missing.starts_with("HTTP/1.1 404"), "{missing}");
    assert_clean_exit(backend);

    // Metric: seconds histogram with ms..s buckets and only the three attributes.
    let histogram = request_histogram(&receiver).expect("no request histogram was exported");
    assert_eq!(histogram.unit, "s");
    assert_eq!(histogram.bounds.first(), Some(&0.001));
    assert_eq!(histogram.bounds.last(), Some(&10.0));
    let routes: Vec<_> = histogram
        .points
        .iter()
        .map(|(attributes, count)| {
            let mut keys: Vec<_> = attributes.iter().map(|kv| kv.key.as_str()).collect();
            keys.sort_unstable();
            assert_eq!(
                keys,
                [
                    "http.request.method",
                    "http.response.status_code",
                    "http.route"
                ]
            );
            (
                string_attribute(attributes, "http.route").unwrap(),
                string_attribute(attributes, "http.response.status_code").unwrap(),
                *count,
            )
        })
        .collect();
    assert!(
        routes.contains(&("/api/v1/health/live".into(), "200".into(), 1)),
        "{routes:?}"
    );
    assert!(
        routes.contains(&("unmatched".into(), "404".into(), 1)),
        "{routes:?}"
    );

    // Resource attributes on every signal.
    let resource = receiver
        .metric_requests()
        .into_iter()
        .find_map(|request| request.resource_metrics.into_iter().next()?.resource)
        .unwrap();
    assert_eq!(
        string_attribute(&resource.attributes, "service.name").as_deref(),
        Some("bjj-backend")
    );
    assert_eq!(
        string_attribute(&resource.attributes, "deployment.environment.name").as_deref(),
        Some("dev-local")
    );
    assert!(string_attribute(&resource.attributes, "service.version").is_some());

    // Trace: the 404 is traced; the health probe is not.
    let spans: Vec<_> = receiver
        .trace_requests()
        .into_iter()
        .flat_map(|request| request.resource_spans)
        .flat_map(|resource| resource.scope_spans)
        .flat_map(|scope| scope.spans)
        .collect();
    assert_eq!(spans.len(), 1, "{spans:#?}");
    let span = &spans[0];
    assert_eq!(span.name, "GET");
    assert_eq!(
        string_attribute(&span.attributes, "http.route").as_deref(),
        Some("unmatched")
    );
    assert_eq!(
        string_attribute(&span.attributes, "http.response.status_code").as_deref(),
        Some("404")
    );

    // Log: a record emitted while handling the request carries that trace's id.
    let records: Vec<_> = receiver
        .log_requests()
        .into_iter()
        .flat_map(|request| request.resource_logs)
        .flat_map(|resource| resource.scope_logs)
        .flat_map(|scope| scope.log_records)
        .collect();
    assert!(!records.is_empty());
    let correlated = records
        .iter()
        .find(|record| record.trace_id == span.trace_id)
        .expect("no log record carries the request's trace id");
    assert_eq!(correlated.span_id, span.span_id);

    // Nothing sensitive or high-cardinality left the process.
    let everything = receiver.everything_lossy();
    for leaked in [
        "header-secret",
        "cookie-secret",
        "query-secret",
        "Bearer",
        "1234",
    ] {
        assert!(!everything.contains(leaked), "{leaked} was exported");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn metrics_are_exported_even_when_no_trace_is_sampled() {
    let (receiver, endpoint) = Receiver::start().await;
    let backend = start(&exporting_env(&endpoint, "0.0"));

    backend.get("/api/v1/missing").await;
    backend.get("/api/v1/health/live").await;
    assert_clean_exit(backend);

    let histogram = request_histogram(&receiver).expect("no request histogram was exported");
    assert_eq!(
        histogram.points.iter().map(|(_, count)| count).sum::<u64>(),
        2
    );
    let spans = receiver
        .trace_requests()
        .into_iter()
        .flat_map(|request| request.resource_spans)
        .flat_map(|resource| resource.scope_spans)
        .flat_map(|scope| scope.spans)
        .count();
    assert_eq!(spans, 0, "ratio 0.0 must not export spans");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unreachable_collector_neither_blocks_requests_nor_floods_the_logs() {
    // A port nothing listens on: bind to learn a free one, then close it.
    let closed = {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", probe.local_addr().unwrap())
    };
    let backend = start(&exporting_env(&closed, "1.0"));

    let started = Instant::now();
    for _ in 0..50 {
        let response = backend.get("/api/v1/missing").await;
        assert!(response.starts_with("HTTP/1.1 404"), "{response}");
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(4500),
        "50 requests took {elapsed:?}"
    );

    // Several export attempts fail (batches every 100 ms).
    tokio::time::sleep(Duration::from_secs(2)).await;
    let output = assert_clean_exit(backend);

    let warnings: Vec<_> = output
        .iter()
        .filter(|line| line.contains("telemetry pipeline problem"))
        .collect();
    assert!(
        !warnings.is_empty(),
        "no warning about the failing export:\n{output:#?}"
    );
    assert!(
        warnings.len() <= 3,
        "expected at most one warning per kind of failure, got {}:\n{warnings:#?}",
        warnings.len()
    );
    assert!(
        warnings.iter().all(|line| line.contains("WARN")),
        "{warnings:#?}"
    );
    assert!(
        !output.iter().any(|line| line.contains("opentelemetry_sdk")),
        "raw SDK export errors leaked to the console:\n{output:#?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_flush_to_a_collector_that_never_answers_is_bounded() {
    // Accepts connections into the kernel backlog and never reads or replies, so every export
    // hangs until its timeout.
    let blackhole = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", blackhole.local_addr().unwrap());
    let backend = start(&exporting_env(&endpoint, "1.0"));
    assert!(
        backend
            .get("/api/v1/missing")
            .await
            .starts_with("HTTP/1.1 404")
    );
    // Let the batch processors start exporting, so the final flush has work to time out on.
    tokio::time::sleep(Duration::from_millis(500)).await;

    let signalled = Instant::now();
    backend.signal("TERM");
    let (status, output) = backend.wait(Duration::from_secs(15));
    let elapsed = signalled.elapsed();

    assert!(status.success(), "{status:?}\n{output:#?}");
    // The metrics reader alone waits 5 s when asked politely; the guard enforces one deadline.
    assert!(
        elapsed < Duration::from_millis(4500),
        "shutdown took {elapsed:?}\n{output:#?}"
    );
    drop(blackhole);
}
