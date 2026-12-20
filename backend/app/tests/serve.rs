#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers are not `#[test]` fns

use std::time::Duration;

use bjj_backend::{composition, config::AppConfig, server};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
};

async fn http_get(addr: std::net::SocketAddr, path: &str) -> String {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    response
}

const UNREACHABLE_DATABASE_URL: &str = "postgres://nobody:not-a-password@127.0.0.1:1/nodb";

fn config(database_url: &str) -> AppConfig {
    AppConfig::from_lookup(|key| match key {
        "BJJ_ENV" => Some("dev-local".to_owned()),
        "BJJ_DATABASE_URL" => Some(database_url.to_owned()),
        _ => None,
    })
    .unwrap()
}

#[tokio::test]
async fn serves_readiness_when_the_database_is_up() {
    let Ok(url) = std::env::var("BJJ_DATABASE_URL") else {
        eprintln!("BJJ_DATABASE_URL is not set; skipping database test");
        return;
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = composition::compose(&config(&url));
    tokio::spawn(server::serve(listener, router, std::future::pending()));

    let response = http_get(addr, "/api/v1/health/ready").await;

    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.ends_with(r#"{"status":"ok"}"#), "{response}");
}

#[tokio::test]
async fn starts_and_stays_live_while_the_database_is_down() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = composition::compose(&config(UNREACHABLE_DATABASE_URL));
    tokio::spawn(server::serve(listener, router, std::future::pending()));

    let live = http_get(addr, "/api/v1/health/live").await;
    let ready = http_get(addr, "/api/v1/health/ready").await;

    assert!(live.starts_with("HTTP/1.1 200"), "{live}");
    assert!(ready.starts_with("HTTP/1.1 503"), "{ready}");
    assert!(ready.contains("application/problem+json"), "{ready}");
    for leak in ["127.0.0.1:1", "nobody", "not-a-password", "nodb"] {
        assert!(!ready.contains(leak), "{ready} leaks {leak}");
    }
}

#[tokio::test]
async fn serves_liveness_then_shuts_down_gracefully() {
    let config = config(UNREACHABLE_DATABASE_URL);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel::<()>();
    let server = tokio::spawn(server::serve(
        listener,
        composition::compose(&config),
        async {
            let _ = stopped.await;
        },
    ));

    let response = http_get(addr, "/api/v1/health/live").await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.ends_with(r#"{"status":"ok"}"#), "{response}");

    stop.send(()).unwrap();
    let outcome = tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .expect("server did not shut down in time");
    outcome.unwrap().unwrap();
}
