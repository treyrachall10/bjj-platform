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

#[tokio::test]
async fn serves_liveness_then_shuts_down_gracefully() {
    let config =
        AppConfig::from_lookup(|key| (key == "BJJ_ENV").then(|| "dev-local".to_owned())).unwrap();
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
