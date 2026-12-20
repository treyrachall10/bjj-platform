#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers are not `#[test]` fns

//! Real termination signals delivered to the real binary.

mod support;

use std::time::Duration;

use support::Backend;

async fn graceful_exit_on(signal: &str, name: &str) {
    let backend = Backend::start(&[("BJJ_ENV", "dev-local")]);
    let response = backend.get("/api/v1/health/live").await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");

    backend.signal(signal);
    let (status, output) = backend.wait(Duration::from_secs(10));

    assert!(status.success(), "{status:?}\n{output:#?}");
    let lines = output.join("\n");
    assert!(lines.contains("shutdown signal received"), "{lines}");
    assert!(lines.contains(name), "{lines}");
    assert!(lines.contains("shutdown complete"), "{lines}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sigterm_drains_and_exits_zero() {
    graceful_exit_on("TERM", "SIGTERM").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sigint_drains_and_exits_zero() {
    graceful_exit_on("INT", "SIGINT").await;
}
