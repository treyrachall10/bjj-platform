//! Turns the OpenTelemetry SDK's own error reports into rate-limited WARN lines.
//!
//! The SDK reports every failed export as an ERROR event from its internal logging, once per
//! batch (once per second per signal while an endpoint is down). Telemetry export failing must
//! not look like an application error nor flood the logs, so those events are hidden from the
//! console and this layer re-emits at most one WARN per SDK report type per window.

use std::{
    collections::HashMap,
    fmt,
    sync::Mutex,
    time::{Duration, Instant},
};

use tracing::{
    Event, Level, Subscriber,
    callsite::Identifier,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, layer::Context};

/// Target of the re-emitted warning. Excluded from log export (see `init`).
pub(crate) const REPORT_TARGET: &str = "bjj_observability::telemetry";

pub(crate) struct ExportFailureReporter {
    window: Duration,
    last_reported: Mutex<HashMap<Identifier, Instant>>,
}

impl ExportFailureReporter {
    pub(crate) fn new(window: Duration) -> Self {
        Self {
            window,
            last_reported: Mutex::new(HashMap::new()),
        }
    }

    fn is_due(&self, callsite: Identifier) -> bool {
        let now = Instant::now();
        let Ok(mut last_reported) = self.last_reported.lock() else {
            return false;
        };
        match last_reported.get(&callsite) {
            Some(previous) if now.duration_since(*previous) < self.window => false,
            _ => {
                last_reported.insert(callsite, now);
                true
            }
        }
    }
}

/// Whether the SDK (not the application) emitted this problem report.
pub(crate) fn is_sdk_problem(target: &str, level: Level) -> bool {
    target.starts_with("opentelemetry") && level <= Level::WARN
}

impl<S: Subscriber> Layer<S> for ExportFailureReporter {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let metadata = event.metadata();
        if !is_sdk_problem(metadata.target(), *metadata.level())
            || !self.is_due(metadata.callsite())
        {
            return;
        }
        let mut fields = SdkFields::default();
        event.record(&mut fields);
        let component = metadata.name();
        let error = fields.error.unwrap_or_else(|| "none".to_owned());
        // `tracing` drops events emitted from inside a subscriber callback, so the warning is
        // emitted from a short-lived thread. At most one is spawned per window and kind.
        let _ = std::thread::Builder::new()
            .name("telemetry-warning".to_owned())
            .spawn(move || {
                tracing::warn!(
                    target: REPORT_TARGET,
                    component,
                    error,
                    "telemetry pipeline problem; telemetry may be dropped until it recovers"
                );
            });
    }
}

#[derive(Default)]
struct SdkFields {
    error: Option<String>,
}

impl Visit for SdkFields {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "error" {
            self.error = Some(format!("{value:?}"));
        }
    }
}
