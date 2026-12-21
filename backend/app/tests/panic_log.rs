//! The panic hook logs a panic at ERROR with its location and never with runtime data.
//!
//! Own test binary because the panic hook is process-global.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use axum::{Router, body::Body, http::Request, routing::get};
use bjj_backend::{
    config::AppConfig,
    http::{errors, layers},
};
use tower::ServiceExt;
use tracing_subscriber::fmt::MakeWriter;

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Captured {
    type Writer = Captured;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

async fn static_panic() -> &'static str {
    panic!("static message");
}

async fn formatted_panic() -> &'static str {
    let secret = "hunter2";
    panic!("user data: {secret}");
}

#[tokio::test]
async fn panics_are_logged_with_location_and_without_runtime_data() {
    let logs = Captured::default();
    let _subscriber = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_writer(logs.clone())
            .with_ansi(false)
            .finish(),
    );
    errors::install_panic_hook();
    let config = AppConfig::from_lookup(|key| match key {
        "BJJ_ENV" => Some("dev-local".to_owned()),
        // The middleware stack never opens a database connection; the URL only has to be valid.
        "BJJ_DATABASE_URL" => Some("postgres://nobody:not-a-password@127.0.0.1:1/nodb".to_owned()),
        _ => None,
    })
    .unwrap();
    let app = layers::stack(
        Router::new()
            .route("/static", get(static_panic))
            .route("/formatted", get(formatted_panic)),
        &config,
    );

    for path in ["/static", "/formatted"] {
        let response = app
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), 500);
    }

    drop(std::panic::take_hook());
    let logs = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    assert!(logs.contains("ERROR"), "{logs}");
    assert!(logs.contains("panic_log.rs"), "{logs}");
    assert!(logs.contains("static message"), "{logs}");
    assert!(logs.contains("message withheld"), "{logs}");
    assert!(!logs.contains("hunter2"), "{logs}");
    assert!(!logs.contains("Service panicked"), "{logs}");
    assert!(
        logs.contains("request failed with a server error"),
        "{logs}"
    );
    assert!(logs.contains("request_id="), "{logs}");
}
