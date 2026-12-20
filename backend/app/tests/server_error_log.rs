//! A server error is logged once, by the problem responses middleware (M1-03), and not a second
//! time by the request trace layer (M1-04).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    io,
    sync::{Arc, Mutex},
};

use axum::{Router, body::Body, http::Request, http::StatusCode, routing::get};
use bjj_backend::{config::AppConfig, http::layers};
use tower::ServiceExt;

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl io::Write for Captured {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn a_server_error_produces_exactly_one_error_log_line() {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    let _default = tracing::subscriber::set_default(subscriber);

    let config = AppConfig::from_lookup(|key| match key {
        "BJJ_ENV" => Some("dev-local".to_owned()),
        "BJJ_DATABASE_URL" => Some("postgres://nobody:not-a-password@127.0.0.1:1/nodb".to_owned()),
        _ => None,
    })
    .unwrap();
    let app = layers::stack(
        Router::new().route("/boom", get(|| async { StatusCode::INTERNAL_SERVER_ERROR })),
        &config,
    );

    let response = app
        .oneshot(Request::get("/boom").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);

    let logs = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    let errors: Vec<&str> = logs
        .lines()
        .filter(|line| line.contains(" ERROR "))
        .collect();
    assert_eq!(errors.len(), 1, "{logs}");
    assert!(
        errors[0].contains("request failed with a server error"),
        "{logs}"
    );
    assert!(
        errors[0].contains("http.request"),
        "carries the request span: {logs}"
    );
}
