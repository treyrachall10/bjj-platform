//! Database instruments and the helper that observes one database operation.

use std::{future::Future, time::Instant};

use opentelemetry::{
    KeyValue,
    metrics::{Counter, Histogram, Meter, ObservableUpDownCounter},
};
use sqlx::PgPool;
use tracing::Instrument;

const DB_SYSTEM: &str = "postgresql";
const POOL_NAME: &str = "primary";

/// Why a transaction failed. A closed set so the metric stays low-cardinality; ordinary error
/// returns from a use case (validation, not found) are not failures and are not counted.
#[derive(Clone, Copy, Debug)]
pub(crate) enum FailureReason {
    Begin,
    Commit,
    Rollback,
    RollbackOnly,
}

impl FailureReason {
    fn as_str(self) -> &'static str {
        match self {
            Self::Begin => "begin",
            Self::Commit => "commit",
            Self::Rollback => "rollback",
            Self::RollbackOnly => "rollback_only",
        }
    }
}

pub(crate) struct Instruments {
    operation_duration: Histogram<f64>,
    transaction_failures: Counter<u64>,
    // Held so the pool callbacks stay registered for the life of the pool.
    _connection_count: ObservableUpDownCounter<i64>,
    _connection_max: ObservableUpDownCounter<i64>,
}

impl Instruments {
    pub(crate) fn new(meter: &Meter, pool: &PgPool) -> Self {
        let counted = pool.clone();
        let connection_count = meter
            .i64_observable_up_down_counter("db.client.connection.count")
            .with_description("Connections in the pool, by state.")
            .with_unit("{connection}")
            .with_callback(move |observer| {
                let size = i64::from(counted.size());
                let idle = i64::try_from(counted.num_idle()).unwrap_or(i64::MAX);
                for (state, count) in [("idle", idle), ("used", (size - idle).max(0))] {
                    observer.observe(
                        count,
                        &[
                            KeyValue::new("db.client.connection.pool.name", POOL_NAME),
                            KeyValue::new("db.client.connection.state", state),
                        ],
                    );
                }
            })
            .build();

        let sized = pool.clone();
        let connection_max = meter
            .i64_observable_up_down_counter("db.client.connection.max")
            .with_description("Maximum number of connections in the pool.")
            .with_unit("{connection}")
            .with_callback(move |observer| {
                observer.observe(
                    i64::from(sized.options().get_max_connections()),
                    &[KeyValue::new("db.client.connection.pool.name", POOL_NAME)],
                );
            })
            .build();

        Self {
            operation_duration: meter
                .f64_histogram("db.client.operation.duration")
                .with_description("Duration of database client operations.")
                .with_unit("s")
                .build(),
            transaction_failures: meter
                .u64_counter("bjj.db.transaction.failures")
                .with_description("Transactions that failed to begin, commit or roll back, or were rolled back because a participant did not complete.")
                .with_unit("{transaction}")
                .build(),
            _connection_count: connection_count,
            _connection_max: connection_max,
        }
    }

    pub(crate) fn transaction_failed(&self, reason: FailureReason) {
        self.transaction_failures
            .add(1, &[KeyValue::new("reason", reason.as_str())]);
    }

    /// Runs `operation` inside a child span and records its duration. Neither carries SQL text,
    /// parameters or values.
    pub(crate) async fn observe<T, E>(
        &self,
        name: &'static str,
        operation: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        let span = tracing::info_span!(
            "db.operation",
            otel.name = name,
            otel.kind = "client",
            db.system.name = DB_SYSTEM,
            db.operation.name = name,
        );
        self.timed(name, operation.instrument(span)).await
    }

    /// Records the duration of `operation` without creating a span. For work that has no request
    /// to be a child of, such as readiness probes, where a span would be an orphan root trace.
    pub(crate) async fn timed<T, E>(
        &self,
        name: &'static str,
        operation: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        let started = Instant::now();
        let result = operation.await;

        let mut attributes = vec![
            KeyValue::new("db.system.name", DB_SYSTEM),
            KeyValue::new("db.operation.name", name),
        ];
        if result.is_err() {
            attributes.push(KeyValue::new("error.type", "error"));
        }
        self.operation_duration
            .record(started.elapsed().as_secs_f64(), &attributes);
        result
    }
}
