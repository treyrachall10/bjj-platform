#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)] // shared by several test files

//! Runs the real `bjj-backend` binary against a fake OTLP receiver.

use std::{
    io::{BufRead, BufReader},
    net::SocketAddr,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use axum::{Router, body::Bytes, extract::Path, extract::State, routing::post};
use opentelemetry_proto::tonic::{
    collector::{
        logs::v1::ExportLogsServiceRequest, metrics::v1::ExportMetricsServiceRequest,
        trace::v1::ExportTraceServiceRequest,
    },
    common::v1::{KeyValue, any_value::Value},
    metrics::v1::metric::Data,
};
use prost::Message;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

/// One captured OTLP request: the signal path (`traces`, `metrics`, `logs`) and the raw body.
type Captured = (String, Vec<u8>);

#[derive(Clone, Default)]
pub struct Receiver {
    requests: Arc<Mutex<Vec<Captured>>>,
}

impl Receiver {
    /// Starts a receiver on a free loopback port and returns it with its base URL.
    pub async fn start() -> (Self, String) {
        let receiver = Self::default();
        let app = Router::new()
            .route("/v1/{signal}", post(capture))
            .with_state(receiver.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        (receiver, url)
    }

    fn bodies(&self, signal: &str) -> Vec<Vec<u8>> {
        let requests = self.requests.lock().unwrap();
        requests
            .iter()
            .filter(|(path, _)| path == signal)
            .map(|(_, body)| body.clone())
            .collect()
    }

    pub fn trace_requests(&self) -> Vec<ExportTraceServiceRequest> {
        self.bodies("traces")
            .iter()
            .map(|body| ExportTraceServiceRequest::decode(body.as_slice()).unwrap())
            .collect()
    }

    pub fn metric_requests(&self) -> Vec<ExportMetricsServiceRequest> {
        self.bodies("metrics")
            .iter()
            .map(|body| ExportMetricsServiceRequest::decode(body.as_slice()).unwrap())
            .collect()
    }

    pub fn log_requests(&self) -> Vec<ExportLogsServiceRequest> {
        self.bodies("logs")
            .iter()
            .map(|body| ExportLogsServiceRequest::decode(body.as_slice()).unwrap())
            .collect()
    }

    /// Histogram points for `name`, as `(attributes, count)` pairs.
    pub fn histogram_points(&self, name: &str) -> Vec<(Vec<KeyValue>, u64)> {
        self.metric_requests()
            .into_iter()
            .flat_map(|request| request.resource_metrics)
            .flat_map(|resource| resource.scope_metrics)
            .flat_map(|scope| scope.metrics)
            .find(|metric| metric.name == name)
            .and_then(|metric| match metric.data? {
                Data::Histogram(histogram) => Some(
                    histogram
                        .data_points
                        .into_iter()
                        .map(|point| (point.attributes, point.count))
                        .collect(),
                ),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// True when a histogram point for `name` carries every expected attribute.
    pub fn metric_has_attributes(&self, name: &str, expected: &[(&str, &str)]) -> bool {
        self.histogram_points(name).iter().any(|(attributes, _)| {
            expected
                .iter()
                .all(|(key, value)| string_attribute(attributes, key).as_deref() == Some(*value))
        })
    }

    /// Everything received, as text, for scanning for data that must not be there.
    pub fn everything_lossy(&self) -> String {
        let requests = self.requests.lock().unwrap();
        requests
            .iter()
            .map(|(_, body)| String::from_utf8_lossy(body).into_owned())
            .collect()
    }
}

async fn capture(
    State(receiver): State<Receiver>,
    Path(signal): Path<String>,
    body: Bytes,
) -> &'static str {
    receiver
        .requests
        .lock()
        .unwrap()
        .push((signal, body.to_vec()));
    ""
}

pub struct Backend {
    child: Child,
    pub addr: SocketAddr,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Backend {
    /// Starts the binary with exactly `env` (plus a free bind address) and waits until it
    /// listens.
    pub fn start(env: &[(&str, &str)]) -> Self {
        let addr = {
            let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            probe.local_addr().unwrap()
        };
        let mut child = Command::new(env!("CARGO_BIN_EXE_bjj-backend"))
            .env_clear()
            // The pool is lazy, so a valid URL is enough for tests that only start the process.
            .env(
                "BJJ_DATABASE_URL",
                "postgres://nobody:not-a-password@127.0.0.1:1/nodb",
            )
            .env("BJJ_HTTP_BIND_ADDR", addr.to_string())
            .envs(env.iter().copied())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let lines = Arc::new(Mutex::new(Vec::new()));
        let sink = lines.clone();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                sink.lock().unwrap().push(line);
            }
        });
        let backend = Self { child, addr, lines };
        backend.wait_for_line("listening", Duration::from_secs(20));
        backend
    }

    pub fn output(&self) -> Vec<String> {
        self.lines.lock().unwrap().clone()
    }

    pub fn wait_for_line(&self, needle: &str, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if self.output().iter().any(|line| line.contains(needle)) {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!(
            "no output line containing {needle:?}; got {:#?}",
            self.output()
        );
    }

    pub async fn get(&self, path: &str) -> String {
        self.get_with(path, "").await
    }

    pub async fn get_with(&self, path: &str, extra_headers: &str) -> String {
        let mut stream = TcpStream::connect(self.addr).await.unwrap();
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n{extra_headers}\r\n"
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        response
    }

    /// Sends a real signal to the process (`TERM`, `INT`).
    pub fn signal(&self, name: &str) {
        let status = Command::new("kill")
            .arg(format!("-{name}"))
            .arg(self.child.id().to_string())
            .status()
            .unwrap();
        assert!(status.success(), "kill -{name} failed");
    }

    /// Waits for the process to exit and returns its status and complete output.
    pub fn wait(mut self, timeout: Duration) -> (ExitStatus, Vec<String>) {
        let deadline = Instant::now() + timeout;
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "process did not exit in time");
            thread::sleep(Duration::from_millis(20));
        };
        // The reader thread ends when the pipe closes; give it a moment to drain.
        thread::sleep(Duration::from_millis(100));
        (status, self.output())
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// String or integer attribute value, used by telemetry assertions.
pub fn string_attribute(attributes: &[KeyValue], key: &str) -> Option<String> {
    attributes.iter().find(|kv| kv.key == key).and_then(|kv| {
        match kv.value.as_ref()?.value.as_ref()? {
            Value::StringValue(text) => Some(text.clone()),
            Value::IntValue(number) => Some(number.to_string()),
            _ => None,
        }
    })
}
