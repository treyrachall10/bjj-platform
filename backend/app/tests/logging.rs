#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers are not `#[test]` fns

//! Log format and colour per environment, observed on the binary's standard output.

mod support;

use std::time::Duration;

use support::Backend;

const UNREACHABLE_DATABASE_URL: &str = "postgres://nobody:not-a-password@127.0.0.1:1/nodb";
const CLOUD_DATABASE_URL: &str =
    "postgres://nobody:not-a-password@db.example.internal:5432/nodb?sslmode=require";

async fn run(env: &[(&str, &str)]) -> Vec<String> {
    let backend = Backend::start(env);
    backend.get("/api/v1/health/live").await;
    backend.signal("TERM");
    let (status, output) = backend.wait(Duration::from_secs(10));
    assert!(status.success(), "{status:?}\n{output:#?}");
    output
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn production_logs_are_plain_json_lines() {
    let output = run(&[
        ("BJJ_ENV", "production"),
        ("BJJ_DATABASE_URL", CLOUD_DATABASE_URL),
        ("OTEL_SDK_DISABLED", "true"),
    ])
    .await;

    assert!(!output.is_empty());
    for line in &output {
        assert!(!line.contains('\u{1b}'), "ANSI escape in {line:?}");
        let json: serde_json::Value = serde_json::from_str(line)
            .unwrap_or_else(|error| panic!("not JSON ({error}): {line:?}"));
        for field in ["timestamp", "level", "message", "target"] {
            assert!(json.get(field).is_some(), "{field} missing in {line}");
        }
    }
    let lines = output.join("\n");
    assert!(lines.contains(r#""message":"starting backend""#), "{lines}");
    assert!(
        lines.contains(r#""message":"shutdown complete""#),
        "{lines}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dev_cloud_logs_are_json_lines_too() {
    let output = run(&[
        ("BJJ_ENV", "dev-cloud"),
        ("BJJ_DATABASE_URL", CLOUD_DATABASE_URL),
        ("OTEL_SDK_DISABLED", "true"),
    ])
    .await;

    assert!(
        output
            .iter()
            .all(|line| serde_json::from_str::<serde_json::Value>(line).is_ok())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dev_local_logs_are_human_readable_and_uncoloured_when_piped() {
    let output = run(&[
        ("BJJ_ENV", "dev-local"),
        ("BJJ_DATABASE_URL", UNREACHABLE_DATABASE_URL),
    ])
    .await;

    let lines = output.join("\n");
    assert!(lines.contains("starting backend"), "{lines}");
    assert!(
        !lines.contains('\u{1b}'),
        "ANSI escape in piped output: {lines:?}"
    );
    assert!(
        serde_json::from_str::<serde_json::Value>(&output[0]).is_err(),
        "dev-local should not be JSON: {lines}"
    );
}
