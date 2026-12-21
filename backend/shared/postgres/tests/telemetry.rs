//! Metrics, spans, log output and error text of the database layer.

#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers are not `#[test]` fns

mod common;

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use bjj_postgres::DatabaseUrl;
use bjj_uow::UnitOfWork;
use common::{Fixture, Notes, Telemetry, UNREACHABLE_URL, database_url};
use tracing::{Event, Subscriber, field::Visit};
use tracing_subscriber::{
    Layer,
    layer::{Context, SubscriberExt},
    registry::LookupSpan,
};

macro_rules! fixture {
    ($max:expr) => {{
        let url = database_url().expect("BJJ_DATABASE_URL");
        Fixture::new(&url, $max).await
    }};
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn pool_metrics_report_connection_state_and_maximum() {
    let f = fixture!(3);
    f.database.ping().await.unwrap();

    assert_eq!(
        f.telemetry.value("db.client.connection.max", &[]),
        Some(3.0)
    );
    // The connection returns to the pool in a background task.
    let mut idle = None;
    for _ in 0..40 {
        idle = f.telemetry.value(
            "db.client.connection.count",
            &[("db.client.connection.state", "idle")],
        );
        if idle == Some(1.0) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(idle, Some(1.0));

    let held = f.database.pool().acquire().await.unwrap();
    assert_eq!(
        f.telemetry.value(
            "db.client.connection.count",
            &[("db.client.connection.state", "used")]
        ),
        Some(1.0)
    );
    drop(held);
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn operation_duration_is_recorded_per_operation() {
    let f = fixture!(5);
    f.database.ping().await.unwrap();
    f.uow.begin(None).await.unwrap().commit().await.unwrap();

    for operation in ["ping", "begin", "commit"] {
        let recorded = f.telemetry.value(
            "db.client.operation.duration",
            &[("db.operation.name", operation)],
        );
        assert!(
            recorded >= Some(1.0),
            "no duration recorded for {operation}"
        );
    }
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn metric_attributes_never_contain_sql_text_or_values() {
    let f = fixture!(5);
    let [schema] = f.schemas().await;
    let notes = Notes(&schema);

    let failed = f
        .database
        .observe("failing_select", async {
            sqlx::query("SELECT * FROM table_that_does_not_exist_sentinel")
                .execute(f.database.pool())
                .await
        })
        .await;
    assert!(failed.is_err());
    let mut tx = f.uow.begin(None).await.unwrap();
    notes.add(&mut tx, "row-value-sentinel").await.unwrap();
    tx.commit().await.unwrap();

    let points = f.telemetry.snapshot();
    let failing = points
        .iter()
        .find(|p| {
            p.attributes.get("db.operation.name").map(String::as_str) == Some("failing_select")
        })
        .expect("failed operation is recorded");
    assert_eq!(
        failing.attributes.get("error.type").map(String::as_str),
        Some("error")
    );
    let allowed = [
        "db.system.name",
        "db.operation.name",
        "error.type",
        "reason",
        "db.client.connection.pool.name",
        "db.client.connection.state",
    ];
    for point in &points {
        for (key, value) in &point.attributes {
            assert!(
                allowed.contains(&key.as_str()),
                "unexpected attribute {key}"
            );
            for forbidden in ["SELECT", "INSERT", "sentinel", schema.as_str()] {
                assert!(
                    !value.contains(forbidden),
                    "{key}={value} leaks {forbidden}"
                );
            }
        }
    }
    f.drop_schemas(&[schema]).await;
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn transaction_failures_count_real_failures_only() {
    let f = fixture!(5);
    let [schema] = f.schemas().await;
    let notes = Notes(&schema);
    let failures = |reason: &str| {
        f.telemetry
            .value("bjj.db.transaction.failures", &[("reason", reason)])
    };

    // An ordinary error return (the owner is dropped) is not a failure.
    drop(f.uow.begin(None).await.unwrap());
    f.uow.begin(None).await.unwrap().rollback().await.unwrap();
    assert_eq!(failures("rollback_only"), None);

    // A participant that did not complete.
    let mut owner = f.uow.begin(None).await.unwrap();
    drop(f.uow.begin(Some(&mut owner)).await.unwrap());
    owner.commit().await.unwrap_err();
    assert_eq!(failures("rollback_only"), Some(1.0));

    // COMMIT rejected by a deferred constraint.
    let mut tx = f.uow.begin(None).await.unwrap();
    notes.add_id(&mut tx, 1).await;
    notes.add_id(&mut tx, 1).await;
    tx.commit().await.unwrap_err();
    assert_eq!(failures("commit"), Some(1.0));

    for reason in ["begin", "rollback"] {
        assert_eq!(failures(reason), None);
    }
    f.drop_schemas(&[schema]).await;
}

#[tokio::test]
async fn begin_failure_is_counted_and_reports_unavailable() {
    let telemetry = Telemetry::new();
    let database = common::connect(UNREACHABLE_URL, 1, &telemetry.meter());
    let uow = bjj_postgres::PostgresUnitOfWork::new(database);

    let error = uow.begin(None).await.err().unwrap();

    assert!(error.is_unavailable());
    assert_eq!(
        telemetry.value("bjj.db.transaction.failures", &[("reason", "begin")]),
        Some(1.0)
    );
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn ping_succeeds_against_a_running_database() {
    let f = fixture!(1);
    f.database.ping().await.unwrap();
}

#[tokio::test]
async fn ping_error_text_carries_no_connection_details() {
    let database = common::connect(UNREACHABLE_URL, 1, &Telemetry::new().meter());

    let error = database.ping().await.unwrap_err();

    let text = format!("{error} {error:?}");
    for secret in [
        "127.0.0.1",
        "nobody",
        "not-a-password",
        "nodb",
        "postgres://",
    ] {
        assert!(!text.contains(secret), "{text} leaks {secret}");
    }
    assert!(!error.reason().is_empty());
}

#[tokio::test]
async fn ping_is_bounded_when_the_database_accepts_but_never_answers() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("postgres://u:p@{}/db", listener.local_addr().unwrap());
    let database = common::connect(&url, 1, &Telemetry::new().meter());

    let started = Instant::now();
    let error = database.ping().await.unwrap_err();

    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        ["timeout", "pool_timeout"].contains(&error.reason()),
        "{}",
        error.reason()
    );
    drop(listener);
}

#[test]
fn invalid_url_errors_do_not_echo_the_url() {
    let url = "postgres://user:hunter2@db.internal:notaport/db";

    let error = DatabaseUrl::parse(url).unwrap_err();

    let text = format!("{error} {error:?}");
    for secret in ["hunter2", "user", "db.internal", "notaport"] {
        assert!(!text.contains(secret), "{text} leaks {secret}");
    }
    assert!(DatabaseUrl::parse("not a url").is_err());
    let valid = DatabaseUrl::parse("postgres://u:hunter2@localhost/db").unwrap();
    assert!(!format!("{valid:?} {valid:#?}").contains("hunter2"));
}

// --- tracing capture -------------------------------------------------------------------------

#[derive(Debug, Default)]
struct Captured {
    spans: Vec<CapturedSpan>,
    events: Vec<(String, String)>,
}

#[derive(Debug)]
struct CapturedSpan {
    name: String,
    parent: Option<String>,
    fields: BTreeMap<String, String>,
}

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Captured>>);

struct Fields(BTreeMap<String, String>);

impl Visit for Fields {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.0.insert(field.name().to_owned(), value.to_owned());
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.insert(field.name().to_owned(), format!("{value:?}"));
    }
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Capture {
    fn on_new_span(
        &self,
        attributes: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: Context<'_, S>,
    ) {
        let mut fields = Fields(BTreeMap::new());
        attributes.record(&mut fields);
        let parent = ctx
            .span(id)
            .and_then(|span| span.parent())
            .map(|parent| parent.name().to_owned());
        self.0.lock().unwrap().spans.push(CapturedSpan {
            name: attributes.metadata().name().to_owned(),
            parent,
            fields: fields.0,
        });
    }

    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let mut fields = Fields(BTreeMap::new());
        event.record(&mut fields);
        self.0.lock().unwrap().events.push((
            event.metadata().target().to_owned(),
            format!("{:?}", fields.0),
        ));
    }
}

fn capture() -> (Capture, tracing::subscriber::DefaultGuard) {
    let capture = Capture::default();
    let subscriber = tracing_subscriber::registry().with(capture.clone());
    (capture, tracing::subscriber::set_default(subscriber))
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn database_call_is_a_child_span_without_values() {
    let f = fixture!(1);
    let (capture, _guard) = capture();

    let request = tracing::info_span!("request");
    {
        use tracing::Instrument;
        f.database
            .observe("probe", async {
                sqlx::query("SELECT 1").execute(f.database.pool()).await
            })
            .instrument(request)
            .await
            .unwrap();
    }

    let captured = capture.0.lock().unwrap();
    let db = captured
        .spans
        .iter()
        .find(|s| s.name == "db.operation")
        .expect("database span recorded");
    assert_eq!(db.parent.as_deref(), Some("request"));
    let keys: Vec<_> = db.fields.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "db.operation.name",
            "db.system.name",
            "otel.kind",
            "otel.name"
        ]
    );
    assert_eq!(db.fields["db.operation.name"], "probe");
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn ping_records_a_duration_but_creates_no_span() {
    let f = fixture!(1);
    let (capture, _guard) = capture();

    f.database.ping().await.unwrap();

    assert!(
        capture.0.lock().unwrap().spans.is_empty(),
        "ping must not create a span"
    );
    assert!(
        f.telemetry
            .value(
                "db.client.operation.duration",
                &[("db.operation.name", "ping")]
            )
            .is_some()
    );
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn sql_text_is_never_logged() {
    let f = fixture!(1);
    let (capture, _guard) = capture();

    f.database
        .observe("probe", async {
            sqlx::query("SELECT 'sql-text-sentinel'")
                .execute(f.database.pool())
                .await
        })
        .await
        .unwrap();

    let captured = capture.0.lock().unwrap();
    for (target, fields) in &captured.events {
        assert!(
            !target.starts_with("sqlx"),
            "sqlx logged an event: {target} {fields}"
        );
        assert!(!fields.contains("sql-text-sentinel"), "{fields}");
    }
    for span in &captured.spans {
        assert!(!format!("{:?}", span.fields).contains("sql-text-sentinel"));
    }
}
