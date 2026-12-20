//! Behaviour of the request metrics and trace layers, observed through in-memory exporters.

use std::collections::BTreeMap;

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
};
use opentelemetry::{
    Key, Value,
    trace::{Status, TracerProvider as _},
};
use opentelemetry_sdk::{
    metrics::{
        InMemoryMetricExporter, PeriodicReader, SdkMeterProvider,
        data::{AggregatedMetrics, MetricData},
    },
    trace::{InMemorySpanExporter, SdkTracerProvider, SpanData},
};
use tower::ServiceExt as _;
use tracing_subscriber::layer::SubscriberExt as _;

use super::{metrics, trace};

fn app() -> Router {
    let things = Router::new()
        .route("/things/{id}", get(|| async { "thing" }))
        .route("/boom", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }))
        .route("/health/live", get(|| async { "ok" }))
        .route("/only-post", post(|| async { "posted" }));
    Router::new().nest("/api/v1", things)
}

async fn send(router: &Router, request: Request<Body>) -> StatusCode {
    router.clone().oneshot(request).await.unwrap().status()
}

fn get_request(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

struct Datapoint {
    attributes: BTreeMap<String, String>,
    count: u64,
}

struct Recorded {
    unit: String,
    bounds: Vec<f64>,
    points: Vec<Datapoint>,
}

fn with_metrics(build: impl FnOnce(Router) -> Router) -> (Router, impl Fn() -> Recorded) {
    let exporter = InMemoryMetricExporter::default();
    let provider = SdkMeterProvider::builder()
        .with_reader(PeriodicReader::builder(exporter.clone()).build())
        .build();
    let router = metrics(build(app()), &provider.meter("test"));
    let collect = move || {
        provider.force_flush().unwrap();
        let finished = exporter.get_finished_metrics().unwrap();
        let metric = finished
            .iter()
            .flat_map(|resource| resource.scope_metrics())
            .flat_map(|scope| scope.metrics())
            .find(|metric| metric.name() == "http.server.request.duration")
            .expect("histogram was not exported");
        let AggregatedMetrics::F64(MetricData::Histogram(histogram)) = metric.data() else {
            panic!("http.server.request.duration is not an f64 histogram");
        };
        let mut recorded = Recorded {
            unit: metric.unit().to_owned(),
            bounds: Vec::new(),
            points: Vec::new(),
        };
        for point in histogram.data_points() {
            recorded.bounds = point.bounds().collect();
            recorded.points.push(Datapoint {
                attributes: point
                    .attributes()
                    .map(|kv| (kv.key.to_string(), kv.value.to_string()))
                    .collect(),
                count: point.count(),
            });
        }
        recorded
    };
    (router, collect)
}

trait Provider {
    fn meter(&self, name: &'static str) -> opentelemetry::metrics::Meter;
}

impl Provider for SdkMeterProvider {
    fn meter(&self, name: &'static str) -> opentelemetry::metrics::Meter {
        opentelemetry::metrics::MeterProvider::meter(self, name)
    }
}

fn point<'a>(recorded: &'a Recorded, route: &str, status: &str) -> &'a Datapoint {
    recorded
        .points
        .iter()
        .find(|p| {
            p.attributes["http.route"] == route
                && p.attributes["http.response.status_code"] == status
        })
        .unwrap_or_else(|| {
            panic!(
                "no datapoint for {route} {status}: {:?}",
                recorded
                    .points
                    .iter()
                    .map(|p| &p.attributes)
                    .collect::<Vec<_>>()
            )
        })
}

#[tokio::test]
async fn request_histogram_uses_seconds_with_millisecond_to_second_buckets() {
    let (router, collect) = with_metrics(|router| router);
    send(&router, get_request("/api/v1/things/1")).await;

    let recorded = collect();

    assert_eq!(recorded.unit, "s");
    assert_eq!(recorded.bounds.first(), Some(&0.001));
    assert_eq!(recorded.bounds.last(), Some(&10.0));
    assert!(recorded.bounds.windows(2).all(|pair| pair[0] < pair[1]));
}

#[tokio::test]
async fn matched_requests_are_labelled_by_route_template_not_raw_path() {
    let (router, collect) = with_metrics(|router| router);
    for id in ["1", "2", "3"] {
        send(
            &router,
            get_request(&format!("/api/v1/things/{id}?token=secret")),
        )
        .await;
    }

    let recorded = collect();

    assert_eq!(recorded.points.len(), 1, "one series for three ids");
    let point = point(&recorded, "/api/v1/things/{id}", "200");
    assert_eq!(point.count, 3);
    assert_eq!(point.attributes["http.request.method"], "GET");
}

#[tokio::test]
async fn only_method_route_and_status_are_attributes() {
    let (router, collect) = with_metrics(|router| router);
    let request = Request::get("/api/v1/things/7?token=secret")
        .header("authorization", "Bearer eyJhbGciOi.secret.jwt")
        .header("cookie", "session=secret")
        .header("x-request-id", "abc-123")
        .body(Body::empty())
        .unwrap();
    send(&router, request).await;

    let recorded = collect();

    let keys: Vec<_> = recorded.points[0].attributes.keys().cloned().collect();
    assert_eq!(
        keys,
        [
            "http.request.method",
            "http.response.status_code",
            "http.route"
        ]
    );
    let values = format!("{:?}", recorded.points[0].attributes);
    for leaked in ["secret", "Bearer", "eyJ", "abc-123", "/7"] {
        assert!(!values.contains(leaked), "{leaked} in {values}");
    }
}

#[tokio::test]
async fn unmatched_paths_share_one_label_and_unknown_methods_collapse() {
    let (router, collect) = with_metrics(|router| router);
    for path in ["/nope", "/api/v1/a", "/api/v1/b/c", "/wp-admin.php?x=1"] {
        assert_eq!(
            send(&router, get_request(path)).await,
            StatusCode::NOT_FOUND
        );
    }
    for method in ["FOO", "BAR"] {
        let request = Request::builder()
            .method(method)
            .uri("/api/v1/things/1")
            .body(Body::empty())
            .unwrap();
        send(&router, request).await;
    }

    let recorded = collect();

    assert_eq!(point(&recorded, "unmatched", "404").count, 4);
    let other: Vec<_> = recorded
        .points
        .iter()
        .filter(|p| p.attributes["http.request.method"] == "_OTHER")
        .collect();
    assert_eq!(other.len(), 1, "FOO and BAR collapse into one series");
    assert_eq!(other[0].count, 2);
}

#[tokio::test]
async fn error_responses_are_counted_with_their_status() {
    let (router, collect) = with_metrics(|router| router);
    send(&router, get_request("/api/v1/boom")).await;
    send(
        &router,
        Request::get("/api/v1/only-post")
            .body(Body::empty())
            .unwrap(),
    )
    .await;

    let recorded = collect();

    assert_eq!(point(&recorded, "/api/v1/boom", "500").count, 1);
    assert_eq!(point(&recorded, "/api/v1/only-post", "405").count, 1);
}

#[tokio::test]
async fn health_requests_are_counted_in_metrics() {
    let (router, collect) = with_metrics(|router| router);
    send(&router, get_request("/api/v1/health/live")).await;

    assert_eq!(point(&collect(), "/api/v1/health/live", "200").count, 1);
}

fn attribute(span: &SpanData, key: &str) -> Option<Value> {
    span.attributes
        .iter()
        .find(|kv| kv.key == Key::new(key.to_owned()))
        .map(|kv| kv.value.clone())
}

async fn traced(requests: Vec<Request<Body>>) -> Vec<SpanData> {
    let exporter = InMemorySpanExporter::default();
    let provider = SdkTracerProvider::builder()
        .with_simple_exporter(exporter.clone())
        .build();
    let subscriber = tracing_subscriber::registry()
        .with(tracing_opentelemetry::layer().with_tracer(provider.tracer("test")));
    let _guard = tracing::subscriber::set_default(subscriber);

    let router = trace(app(), vec!["/api/v1/health/".to_owned()]);
    for request in requests {
        send(&router, request).await;
    }
    provider.force_flush().unwrap();
    exporter.get_finished_spans().unwrap()
}

#[tokio::test]
async fn a_request_span_is_named_from_the_route_and_carries_method_route_status_and_id() {
    let request = Request::get("/api/v1/things/42?token=secret")
        .header("x-request-id", "7f9c2d1e-0000-4000-8000-123456789abc")
        .header("authorization", "Bearer secret-jwt")
        .body(Body::empty())
        .unwrap();

    let spans = traced(vec![request]).await;

    assert_eq!(spans.len(), 1);
    let span = &spans[0];
    assert_eq!(span.name, "GET /api/v1/things/{id}");
    assert_eq!(span.span_kind, opentelemetry::trace::SpanKind::Server);
    assert_eq!(attribute(span, "http.request.method"), Some("GET".into()));
    assert_eq!(
        attribute(span, "http.route"),
        Some("/api/v1/things/{id}".into())
    );
    assert_eq!(
        attribute(span, "http.response.status_code"),
        Some(200.into())
    );
    assert_eq!(
        attribute(span, "request.id"),
        Some("7f9c2d1e-0000-4000-8000-123456789abc".into())
    );
    assert_eq!(span.status, Status::Unset);
    let everything = format!("{span:?}");
    for leaked in ["secret", "Bearer", "token", "/42"] {
        assert!(!everything.contains(leaked), "{leaked} in {everything}");
    }
}

#[tokio::test]
async fn server_errors_mark_the_span_as_failed() {
    let spans = traced(vec![get_request("/api/v1/boom")]).await;

    assert_eq!(spans[0].name, "GET /api/v1/boom");
    assert_eq!(
        attribute(&spans[0], "http.response.status_code"),
        Some(500.into())
    );
    assert_eq!(spans[0].status, Status::error(""));
}

#[tokio::test]
async fn unmatched_requests_get_a_span_named_by_method_only() {
    let spans = traced(vec![get_request("/private/path/1234?x=y")]).await;

    assert_eq!(spans[0].name, "GET");
    assert_eq!(attribute(&spans[0], "http.route"), Some("unmatched".into()));
    assert_eq!(
        attribute(&spans[0], "http.response.status_code"),
        Some(404.into())
    );
    assert!(!format!("{:?}", spans[0]).contains("1234"));
}

#[tokio::test]
async fn health_probes_get_no_span() {
    let spans = traced(vec![get_request("/api/v1/health/live")]).await;

    assert!(spans.is_empty(), "{spans:?}");
}

#[tokio::test]
async fn untrusted_request_ids_are_not_copied_into_spans() {
    for id in ["has space", &"a".repeat(65), "<script>"] {
        let request = Request::get("/api/v1/things/1")
            .header("x-request-id", id)
            .body(Body::empty())
            .unwrap();
        let spans = traced(vec![request]).await;
        assert_eq!(attribute(&spans[0], "request.id"), None, "{id}");
    }
}
