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
