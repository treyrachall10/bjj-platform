//! Shared helpers for the integration tests.
//!
//! Database-backed tests run against the Compose PostgreSQL (`docker compose up -d --wait`) and
//! read its URL from `BJJ_DATABASE_URL`. Without that variable they print a note and return, so
//! `cargo test` still works on a machine with no database; CI and the M1 validation set it.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)] // each test binary uses a different subset

use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicU32, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use bjj_postgres::{Database, DatabaseUrl, PostgresUnitOfWork, connection};
use bjj_uow::{Transaction, UowError};
use opentelemetry::{KeyValue, metrics::Meter};
use opentelemetry_sdk::metrics::{
    InMemoryMetricExporter, PeriodicReader, SdkMeterProvider,
    data::{AggregatedMetrics, MetricData},
};
use sqlx::AssertSqlSafe;

pub const UNREACHABLE_URL: &str = "postgres://nobody:not-a-password@127.0.0.1:1/nodb";

pub fn connect(url: &str, max_connections: u32, meter: &Meter) -> Database {
    Database::connect_lazy(&DatabaseUrl::parse(url).unwrap(), max_connections, meter)
}

pub fn database_url() -> Option<String> {
    let url = std::env::var("BJJ_DATABASE_URL")
        .ok()
        .filter(|u| !u.is_empty());
    if url.is_none() {
        eprintln!("BJJ_DATABASE_URL is not set; skipping database test");
    }
    url
}

/// Meter backed by an in-memory exporter, so tests read what the code under test recorded.
pub struct Telemetry {
    provider: SdkMeterProvider,
    exporter: InMemoryMetricExporter,
}

#[derive(Debug)]
pub struct Point {
    pub name: String,
    pub attributes: BTreeMap<String, String>,
    /// Sum or gauge value; for histograms, the number of recordings.
    pub value: f64,
}

impl Telemetry {
    pub fn new() -> Self {
        let exporter = InMemoryMetricExporter::default();
        let reader = PeriodicReader::builder(exporter.clone()).build();
        let provider = SdkMeterProvider::builder().with_reader(reader).build();
        Self { provider, exporter }
    }

    pub fn meter(&self) -> Meter {
        use opentelemetry::metrics::MeterProvider as _;
        self.provider.meter("bjj-postgres-test")
    }

    /// Everything recorded so far (cumulative).
    pub fn snapshot(&self) -> Vec<Point> {
        self.exporter.reset();
        self.provider.force_flush().unwrap();
        let mut points = Vec::new();
        for batch in self.exporter.get_finished_metrics().unwrap() {
            for scope in batch.scope_metrics() {
                for metric in scope.metrics() {
                    collect(metric.name(), metric.data(), &mut points);
                }
            }
        }
        points
    }

    pub fn value(&self, name: &str, attributes: &[(&str, &str)]) -> Option<f64> {
        self.snapshot()
            .into_iter()
            .find(|p| {
                p.name == name
                    && attributes
                        .iter()
                        .all(|(k, v)| p.attributes.get(*k).map(String::as_str) == Some(*v))
            })
            .map(|p| p.value)
    }
}

fn attrs<'a>(it: impl Iterator<Item = &'a KeyValue>) -> BTreeMap<String, String> {
    it.map(|kv| (kv.key.to_string(), kv.value.as_str().into_owned()))
        .collect()
}

fn collect(name: &str, data: &AggregatedMetrics, out: &mut Vec<Point>) {
    macro_rules! numbers {
        ($data:expr) => {
            match $data {
                MetricData::Sum(sum) => out.extend(sum.data_points().map(|p| Point {
                    name: name.to_owned(),
                    attributes: attrs(p.attributes()),
                    value: p.value() as f64,
                })),
                MetricData::Gauge(gauge) => out.extend(gauge.data_points().map(|p| Point {
                    name: name.to_owned(),
                    attributes: attrs(p.attributes()),
                    value: p.value() as f64,
                })),
                MetricData::Histogram(histogram) => {
                    out.extend(histogram.data_points().map(|p| Point {
                        name: name.to_owned(),
                        attributes: attrs(p.attributes()),
                        value: p.count() as f64,
                    }))
                }
                MetricData::ExponentialHistogram(_) => {}
            }
        };
    }
    match data {
        AggregatedMetrics::F64(data) => numbers!(data),
        AggregatedMetrics::U64(data) => numbers!(data),
        AggregatedMetrics::I64(data) => numbers!(data),
    }
}

/// A database, a Unit of Work on it and the telemetry that observes them.
pub struct Fixture {
    pub database: Database,
    pub uow: PostgresUnitOfWork,
    pub telemetry: Telemetry,
}

impl Fixture {
    pub async fn new(url: &str, max_connections: u32) -> Self {
        let telemetry = Telemetry::new();
        let database = connect(url, max_connections, &telemetry.meter());
        Self {
            uow: PostgresUnitOfWork::new(database.clone()),
            database,
            telemetry,
        }
    }

    /// Creates uniquely named schemas, each with a `notes (body text)` table and a deferred
    /// unique `ids (id int)` table.
    pub async fn schemas<const N: usize>(&self) -> [String; N] {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let names = std::array::from_fn(|i| {
            format!(
                "uow_test_{}_{}_{}_{i}",
                std::process::id(),
                nanos % 1_000_000_000,
                NEXT.fetch_add(1, Ordering::Relaxed)
            )
        });
        for schema in &names {
            for statement in [
                format!("CREATE SCHEMA {schema}"),
                format!("CREATE TABLE {schema}.notes (body text NOT NULL)"),
                format!("CREATE TABLE {schema}.ids (id int UNIQUE DEFERRABLE INITIALLY DEFERRED)"),
            ] {
                sqlx::query(AssertSqlSafe(statement))
                    .execute(self.database.pool())
                    .await
                    .unwrap();
            }
        }
        names
    }

    pub async fn drop_schemas(&self, schemas: &[String]) {
        for schema in schemas {
            sqlx::query(AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
                .execute(self.database.pool())
                .await
                .unwrap();
        }
    }
}

/// Repository-style helpers, written the way module infrastructure code will be: schema
/// qualified table names, the connection taken from the transaction context.
pub struct Notes<'s>(pub &'s str);

impl Notes<'_> {
    pub async fn add(&self, tx: &mut Transaction<'_>, body: &str) -> Result<(), UowError> {
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO {}.notes (body) VALUES ($1)",
            self.0
        )))
        .bind(body)
        .execute(connection(tx)?)
        .await
        .map_err(|e| UowError::Commit(Box::new(e)))?;
        Ok(())
    }

    pub async fn add_id(&self, tx: &mut Transaction<'_>, id: i32) {
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO {}.ids (id) VALUES ($1)",
            self.0
        )))
        .bind(id)
        .execute(connection(tx).unwrap())
        .await
        .unwrap();
    }

    pub async fn count(&self, database: &Database) -> i64 {
        sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT count(*) FROM {}.notes",
            self.0
        )))
        .fetch_one(database.pool())
        .await
        .unwrap()
    }
}
