#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers are not `#[test]` fns

use std::process::Command;

fn backend() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bjj-backend"));
    command.env_clear();
    command
}

#[test]
fn missing_environment_exits_non_zero_with_clear_message() {
    let output = backend().output().unwrap();

    assert!(!output.status.success());
    let logs = String::from_utf8_lossy(&output.stdout);
    assert!(logs.contains("BJJ_ENV: is required"), "{logs}");
}

#[test]
fn unknown_environment_exits_non_zero_without_echoing_the_value() {
    let output = backend().env("BJJ_ENV", "s3cret-env").output().unwrap();

    assert!(!output.status.success());
    let logs = String::from_utf8_lossy(&output.stdout);
    assert!(logs.contains("BJJ_ENV"), "{logs}");
    assert!(!logs.contains("s3cret-env"), "{logs}");
}

#[test]
fn dev_local_refuses_to_export_telemetry_to_a_remote_host() {
    let output = backend()
        .env("BJJ_ENV", "dev-local")
        .env(
            "OTEL_EXPORTER_OTLP_ENDPOINT",
            "https://collector.production.example.com",
        )
        .output()
        .unwrap();

    assert!(!output.status.success());
    let logs = String::from_utf8_lossy(&output.stdout);
    assert!(logs.contains("OTEL_EXPORTER_OTLP_ENDPOINT"), "{logs}");
    assert!(!logs.contains("production.example.com"), "{logs}");
}

#[test]
fn production_without_a_telemetry_decision_refuses_to_start() {
    let output = backend().env("BJJ_ENV", "production").output().unwrap();

    assert!(!output.status.success());
    let logs = String::from_utf8_lossy(&output.stdout);
    assert!(logs.contains("OTEL_SDK_DISABLED"), "{logs}");
    assert!(!logs.contains('\u{1b}'), "ANSI escape in {logs:?}");
}
