//! The reporter emits from another thread, so it needs the process-wide subscriber; this file
//! holds the only test that installs one.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread::sleep,
    time::{Duration, Instant},
};

use tracing::{Event, Level, Subscriber};
use tracing_subscriber::{
    Layer, layer::Context, layer::SubscriberExt as _, util::SubscriberInitExt as _,
};

struct CountWarnings(Arc<AtomicUsize>);

impl<S: Subscriber> Layer<S> for CountWarnings {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let metadata = event.metadata();
        if metadata.target() == "bjj_observability::telemetry" && *metadata.level() == Level::WARN {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
}

fn sdk_error() {
    tracing::error!(target: "opentelemetry_sdk", error = "network error", "export failed");
}

fn wait_for(warnings: &AtomicUsize, expected: usize) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while warnings.load(Ordering::SeqCst) < expected && Instant::now() < deadline {
        sleep(Duration::from_millis(10));
    }
    // A late duplicate would show up here.
    sleep(Duration::from_millis(100));
    assert_eq!(warnings.load(Ordering::SeqCst), expected);
}

#[test]
fn repeated_sdk_errors_become_one_warning_per_window_and_other_events_none() {
    let warnings = Arc::new(AtomicUsize::new(0));
    tracing_subscriber::registry()
        .with(bjj_observability::export_failure_reporter(
            Duration::from_millis(600),
        ))
        .with(CountWarnings(warnings.clone()))
        .init();

    tracing::error!("an application error");
    tracing::warn!(target: "bjj_backend::server", "an application warning");
    tracing::debug!(target: "opentelemetry_sdk", "sdk chatter");
    sleep(Duration::from_millis(100));
    assert_eq!(warnings.load(Ordering::SeqCst), 0);

    for _ in 0..50 {
        sdk_error();
    }
    wait_for(&warnings, 1);

    sleep(Duration::from_millis(600));
    sdk_error();
    wait_for(&warnings, 2);
}
