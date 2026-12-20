//! Database telemetry through the HTTP layer: the DB span is a child of the request span
//! (M1-05 acceptance criterion 5), and a failed readiness probe logs exactly one ERROR.
//!
//! Neither test needs a running database: the span does not depend on what the wrapped future
//! does, and readiness is checked against an unreachable address.

#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers are not `#[test]` fns

use std::sync::{Arc, Mutex};

use axum::{
    Extension, Router,
    body::Body,
    extract::Request,
    http::StatusCode,
    middleware::{self, Next},
    routing::get,
};
use bjj_backend::{config::AppConfig, http};
use bjj_postgres::{Database, DatabaseUrl};
use tower::ServiceExt;
use tracing::{Event, Instrument, Level, Subscriber};
use tracing_subscriber::{
    Layer,
    layer::{Context, SubscriberExt},
    registry::LookupSpan,
};

const UNREACHABLE_URL: &str = "postgres://nobody:not-a-password@127.0.0.1:1/nodb";

#[derive(Default)]
struct Captured {
    /// `(span name, parent span name)`.
    spans: Vec<(String, Option<String>)>,
    error_events: usize,
}

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Captured>>);

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Capture {
    fn on_new_span(
        &self,
        attributes: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: Context<'_, S>,
    ) {
        let parent = ctx
            .span(id)
            .and_then(|span| span.parent())
            .map(|parent| parent.name().to_owned());
        self.0
            .lock()
            .unwrap()
            .spans
            .push((attributes.metadata().name().to_owned(), parent));
    }

    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        if *event.metadata().level() == Level::ERROR {
            self.0.lock().unwrap().error_events += 1;
        }
    }
}

fn capture() -> (Capture, tracing::subscriber::DefaultGuard) {
    let capture = Capture::default();
    let subscriber = tracing_subscriber::registry().with(capture.clone());
    (capture, tracing::subscriber::set_default(subscriber))
}

fn database() -> Database {
    Database::connect_lazy(
        &DatabaseUrl::parse(UNREACHABLE_URL).unwrap(),
        1,
        &opentelemetry::global::meter("test"),
    )
}

fn config() -> AppConfig {
    AppConfig::from_lookup(|key| match key {
        "BJJ_ENV" => Some("dev-local".to_owned()),
        "BJJ_DATABASE_URL" => Some(UNREACHABLE_URL.to_owned()),
        _ => None,
    })
    .unwrap()
}

#[tokio::test]
async fn database_span_is_a_child_of_the_request_span() {
    let (capture, _guard) = capture();

    // Stand-in for the request span the tracing middleware (M1-04) opens around every handler.
    async fn in_request_span(request: Request, next: Next) -> axum::response::Response {
        next.run(request)
            .instrument(tracing::info_span!("request"))
            .await
    }
    async fn handler(Extension(database): Extension<Database>) -> StatusCode {
        database
            .observe("test.operation", async { Ok::<_, ()>(()) })
            .await
            .map_or(StatusCode::INTERNAL_SERVER_ERROR, |()| StatusCode::OK)
    }
    let app = Router::new()
        .route("/traced", get(handler))
        .layer(middleware::from_fn(in_request_span))
        .layer(Extension(database()));

    let response = app
        .oneshot(
            axum::http::Request::get("/traced")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let captured = capture.0.lock().unwrap();
    assert!(
        captured
            .spans
            .contains(&("db.operation".to_owned(), Some("request".to_owned()))),
        "spans: {:?}",
        captured.spans
    );
}

#[tokio::test]
async fn failed_readiness_probe_logs_one_error_and_no_span() {
    let (capture, _guard) = capture();
    let app = http::router(&config()).layer(Extension(database()));

    let response = app
        .oneshot(
            axum::http::Request::get("/api/v1/health/ready")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let captured = capture.0.lock().unwrap();
    assert_eq!(captured.error_events, 1);
    assert!(
        !captured
            .spans
            .iter()
            .any(|(name, _)| name == "db.operation"),
        "readiness must not create a database span: {:?}",
        captured.spans
    );
}
