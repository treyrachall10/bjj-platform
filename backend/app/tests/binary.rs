#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers are not `#[test]` fns

use std::process::Command;

// The backend starts with the database down (the pool is lazy), so a valid URL is enough.
const UNREACHABLE_DATABASE_URL: &str = "postgres://nobody:not-a-password@127.0.0.1:1/nodb";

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
fn missing_database_url_exits_non_zero_naming_the_variable() {
    let output = backend().env("BJJ_ENV", "dev-local").output().unwrap();

    assert!(!output.status.success());
    let logs = String::from_utf8_lossy(&output.stdout);
    assert!(logs.contains("BJJ_DATABASE_URL: is required"), "{logs}");
}

#[test]
fn malformed_database_url_exits_non_zero_without_echoing_it() {
    let output = backend()
        .env("BJJ_ENV", "dev-local")
        .env(
            "BJJ_DATABASE_URL",
            "postgres://leaky-user:hunter2@leaky-host:not-a-port/db",
        )
        .output()
        .unwrap();

    assert!(!output.status.success());
    let logs = String::from_utf8_lossy(&output.stdout);
    assert!(logs.contains("BJJ_DATABASE_URL"), "{logs}");
    for part in ["leaky", "hunter2", "not-a-port"] {
        assert!(!logs.contains(part), "{logs} leaks {part}");
    }
}

#[test]
fn dev_local_refuses_to_export_telemetry_to_a_remote_host() {
    let output = backend()
        .env("BJJ_ENV", "dev-local")
        .env("BJJ_DATABASE_URL", UNREACHABLE_DATABASE_URL)
        .env(
            "OTEL_EXPORTER_OTLP_ENDPOINT",
            "http://collector.production.example.com",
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
    let output = backend()
        .env("BJJ_ENV", "production")
        .env(
            "BJJ_DATABASE_URL",
            "postgres://nobody:not-a-password@db.example.internal:5432/nodb?sslmode=require",
        )
        .output()
        .unwrap();

    assert!(!output.status.success());
    let logs = String::from_utf8_lossy(&output.stdout);
    assert!(logs.contains("OTEL_SDK_DISABLED"), "{logs}");
    assert!(!logs.contains('\u{1b}'), "ANSI escape in {logs:?}");
}

mod shutdown {
    use std::{
        io::{Read, Write},
        net::{SocketAddr, TcpListener, TcpStream},
        process::{Child, Stdio},
        thread::sleep,
        time::{Duration, Instant},
    };

    use super::{UNREACHABLE_DATABASE_URL, backend};

    fn free_addr() -> SocketAddr {
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
    }

    fn wait_until_listening(addr: SocketAddr, child: &mut Child) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while TcpStream::connect(addr).is_err() {
            assert!(child.try_wait().unwrap().is_none(), "backend exited early");
            assert!(Instant::now() < deadline, "backend did not start listening");
            sleep(Duration::from_millis(50));
        }
    }

    fn wait_for_exit(child: &mut Child, within: Duration) -> std::process::ExitStatus {
        let deadline = Instant::now() + within;
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                return status;
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                panic!("backend did not exit in time");
            }
            sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn sigterm_drain_is_bounded_by_the_request_timeout() {
        let addr = free_addr();
        let mut child = backend()
            .env("BJJ_ENV", "dev-local")
            .env("BJJ_DATABASE_URL", UNREACHABLE_DATABASE_URL)
            .env("BJJ_HTTP_BIND_ADDR", addr.to_string())
            .env("BJJ_HTTP_REQUEST_TIMEOUT_SECS", "1")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        wait_until_listening(addr, &mut child);

        // A request whose headers never finish keeps its connection busy forever.
        let mut stalled = TcpStream::connect(addr).unwrap();
        stalled
            .write_all(b"GET /api/v1/health/live HTTP/1.1\r\nHost: test\r\n")
            .unwrap();
        sleep(Duration::from_millis(200));

        let terminated = std::process::Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .unwrap();
        assert!(terminated.success());

        let status = wait_for_exit(&mut child, Duration::from_secs(10));
        let mut logs = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut logs)
            .unwrap();
        assert!(status.success(), "{status:?}\n{logs}");
        assert!(logs.contains("SIGTERM"), "{logs}");
        assert!(logs.contains("drain deadline exceeded"), "{logs}");
        assert!(logs.contains("shutdown complete"), "{logs}");
    }

    #[test]
    fn sigterm_without_open_requests_exits_cleanly_and_quickly() {
        let addr = free_addr();
        let mut child = backend()
            .env("BJJ_ENV", "dev-local")
            .env("BJJ_DATABASE_URL", UNREACHABLE_DATABASE_URL)
            .env("BJJ_HTTP_BIND_ADDR", addr.to_string())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        wait_until_listening(addr, &mut child);

        let terminated = std::process::Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .unwrap();
        assert!(terminated.success());

        let status = wait_for_exit(&mut child, Duration::from_secs(10));
        let mut logs = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut logs)
            .unwrap();
        assert!(status.success(), "{status:?}\n{logs}");
        assert!(!logs.contains("drain deadline exceeded"), "{logs}");
        assert!(logs.contains("shutdown complete"), "{logs}");
    }
}
