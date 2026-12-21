//! API tests for the error contract and the central middleware stack (M1-03).
//!
//! Routes are built here and wrapped with the production `layers::stack`, so the tests cover the
//! real layer order and configuration.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use axum::{
    Json, Router,
    body::{Body, Bytes, to_bytes},
    extract::Path,
    http::{HeaderMap, Request, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use bjj_backend::{config::AppConfig, http::layers};
use bjj_http::ProblemDetails;
use serde::Deserialize;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const FRONTEND: &str = "http://localhost:3000";
// The middleware stack never opens a database connection; the URL only has to be valid.
const DATABASE_URL: &str = "postgres://nobody:not-a-password@127.0.0.1:1/nodb";

fn config(extra: &[(&str, &str)]) -> AppConfig {
    let extra: Vec<(String, String)> = extra
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    AppConfig::from_lookup(|key| {
        if key == "BJJ_ENV" {
            return Some("dev-local".to_owned());
        }
        if key == "BJJ_DATABASE_URL" {
            return Some(DATABASE_URL.to_owned());
        }
        extra.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    })
    .unwrap()
}

#[derive(Deserialize)]
struct Payload {
    #[allow(dead_code)]
    name: String,
}

async fn echo(Json(_): Json<Payload>) -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn by_id(Path(_): Path<u64>) -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn conflict() -> ProblemDetails {
    ProblemDetails::new(StatusCode::CONFLICT).with_detail("A gym with this name already exists.")
}

async fn leaky_failure() -> Response {
    ProblemDetails::new(StatusCode::INTERNAL_SERVER_ERROR)
        .with_detail("connection to postgres://user:hunter2@db failed")
        .into_response()
}

async fn panics() -> &'static str {
    panic!("secret user data: hunter2");
}

async fn sleeps() -> &'static str {
    tokio::time::sleep(Duration::from_secs(60)).await;
    "late"
}

async fn read_all(body: Bytes) -> String {
    body.len().to_string()
}

fn app(config: &AppConfig) -> Router {
    layers::stack(
        Router::new()
            .route("/ok", get(|| async { "ok" }))
            .route("/echo", post(echo))
            .route("/items/{id}", get(by_id))
            .route("/conflict", get(conflict))
            .route("/leaky", get(leaky_failure))
            .route("/panic", get(panics))
            .route("/slow", get(sleeps))
            .route("/bytes", post(read_all)),
        config,
    )
}

async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone().oneshot(request).await.unwrap()
}

fn get_request(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).unwrap()
}

async fn json_body(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn request_id(headers: &HeaderMap) -> String {
    let id = headers["x-request-id"].to_str().unwrap();
    Uuid::parse_str(id).expect("x-request-id is a UUID");
    id.to_owned()
}

/// Asserts the full problem contract and returns the body.
async fn assert_problem(response: Response, status: StatusCode) -> Value {
    assert_eq!(response.status(), status);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/problem+json"
    );
    let id = request_id(response.headers());
    let body = json_body(response).await;

    let object = body.as_object().unwrap();
    let mut keys: Vec<_> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["detail", "instance", "status", "title", "type"]);
    assert_eq!(body["type"], "about:blank");
    assert_eq!(body["status"], status.as_u16());
    assert_eq!(body["instance"], format!("urn:uuid:{id}"));
    assert!(!body["title"].as_str().unwrap().is_empty());
    assert!(!body["detail"].as_str().unwrap().is_empty());
    body
}

#[tokio::test]
async fn successful_responses_are_untouched_and_carry_a_request_id() {
    let app = app(&config(&[]));

    let response = send(&app, get_request("/ok")).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_ne!(
        response.headers()[header::CONTENT_TYPE],
        "application/problem+json"
    );
    request_id(response.headers());
}

#[tokio::test]
async fn request_ids_are_unique_per_request() {
    let app = app(&config(&[]));

    let first = send(&app, get_request("/ok")).await;
    let second = send(&app, get_request("/ok")).await;

    assert_ne!(request_id(first.headers()), request_id(second.headers()));
}

#[tokio::test]
async fn client_supplied_request_ids_are_replaced() {
    let app = app(&config(&[]));
    let supplied = Uuid::new_v4().to_string();

    for value in [supplied.as_str(), "not-a-uuid\u{7e}"] {
        let request = Request::get("/ok")
            .header("x-request-id", value)
            .body(Body::empty())
            .unwrap();
        let response = send(&app, request).await;
        assert_ne!(request_id(response.headers()), value);
    }

    let request = Request::get("/missing")
        .header("x-request-id", &supplied)
        .body(Body::empty())
        .unwrap();
    let body = assert_problem(send(&app, request).await, StatusCode::NOT_FOUND).await;
    assert_ne!(body["instance"], format!("urn:uuid:{supplied}"));
}

#[tokio::test]
async fn unmatched_route_is_a_404_problem() {
    let app = app(&config(&[]));

    let body = assert_problem(
        send(&app, get_request("/nope")).await,
        StatusCode::NOT_FOUND,
    )
    .await;

    assert_eq!(body["title"], "Not Found");
}

#[tokio::test]
async fn wrong_method_is_a_405_problem_and_keeps_the_allow_header() {
    let app = app(&config(&[]));
    let request = Request::delete("/ok").body(Body::empty()).unwrap();

    let response = send(&app, request).await;
    assert_eq!(response.headers()[header::ALLOW], "GET,HEAD");
    assert_problem(response, StatusCode::METHOD_NOT_ALLOWED).await;
}

fn json_request(body: &'static str) -> Request<Body> {
    Request::post("/echo")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap()
}

#[tokio::test]
async fn malformed_json_is_a_400_problem() {
    let app = app(&config(&[]));

    assert_problem(
        send(&app, json_request("{not json")).await,
        StatusCode::BAD_REQUEST,
    )
    .await;
}

#[tokio::test]
async fn json_of_the_wrong_shape_is_a_422_problem() {
    let app = app(&config(&[]));

    assert_problem(
        send(&app, json_request(r#"{"other":1}"#)).await,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
}

#[tokio::test]
async fn missing_json_content_type_is_a_415_problem() {
    let app = app(&config(&[]));
    let request = Request::post("/echo").body(Body::from("{}")).unwrap();

    assert_problem(
        send(&app, request).await,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
    )
    .await;
}

#[tokio::test]
async fn invalid_path_parameter_is_a_400_problem() {
    let app = app(&config(&[]));

    assert_problem(
        send(&app, get_request("/items/not-a-number")).await,
        StatusCode::BAD_REQUEST,
    )
    .await;
}

#[tokio::test]
async fn oversized_declared_body_is_a_413_problem() {
    let app = app(&config(&[("BJJ_HTTP_MAX_BODY_BYTES", "16")]));
    let request = Request::post("/bytes")
        .body(Body::from(vec![b'x'; 17]))
        .unwrap();

    assert_problem(send(&app, request).await, StatusCode::PAYLOAD_TOO_LARGE).await;
}

#[tokio::test]
async fn oversized_streamed_body_is_a_413_problem() {
    let app = app(&config(&[("BJJ_HTTP_MAX_BODY_BYTES", "16")]));
    // No known length, as with chunked transfer encoding, so only the streaming limit can catch it.
    let chunks = futures_util::stream::iter([
        Ok::<_, std::io::Error>(Bytes::from_static(b"0123456789")),
        Ok(Bytes::from_static(b"0123456789")),
    ]);
    let request = Request::post("/bytes")
        .body(Body::from_stream(chunks))
        .unwrap();

    assert_problem(send(&app, request).await, StatusCode::PAYLOAD_TOO_LARGE).await;
}

#[tokio::test(start_paused = true)]
async fn slow_handler_is_a_504_problem() {
    let app = app(&config(&[("BJJ_HTTP_REQUEST_TIMEOUT_SECS", "2")]));

    let body = assert_problem(
        send(&app, get_request("/slow")).await,
        StatusCode::GATEWAY_TIMEOUT,
    )
    .await;

    assert_eq!(body["title"], "Gateway Timeout");
}

#[tokio::test]
async fn panic_is_a_500_problem_without_the_panic_message_and_the_app_keeps_serving() {
    let app = app(&config(&[]));

    let response = send(&app, get_request("/panic")).await;
    let body = assert_problem(response, StatusCode::INTERNAL_SERVER_ERROR).await;
    assert_eq!(body["detail"], "An unexpected error occurred.");
    assert!(!body.to_string().contains("hunter2"));

    assert_eq!(
        send(&app, get_request("/ok")).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn handler_problem_keeps_its_client_detail() {
    let app = app(&config(&[]));

    let body = assert_problem(
        send(&app, get_request("/conflict")).await,
        StatusCode::CONFLICT,
    )
    .await;

    assert_eq!(body["detail"], "A gym with this name already exists.");
}

#[tokio::test]
async fn server_error_detail_is_replaced_with_generic_text() {
    let app = app(&config(&[]));

    let body = assert_problem(
        send(&app, get_request("/leaky")).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
    .await;

    assert_eq!(body["detail"], "An unexpected error occurred.");
    assert!(!body.to_string().contains("hunter2"));
}

fn origin_request(origin: &str) -> Request<Body> {
    Request::get("/ok")
        .header(header::ORIGIN, origin)
        .body(Body::empty())
        .unwrap()
}

fn preflight(origin: &str) -> Request<Body> {
    Request::options("/echo")
        .header(header::ORIGIN, origin)
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
        .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "content-type")
        .body(Body::empty())
        .unwrap()
}

fn cors_app() -> Router {
    app(&config(&[(
        "BJJ_CORS_ALLOWED_ORIGINS",
        "http://localhost:3000, https://app.example.com",
    )]))
}

#[tokio::test]
async fn allowed_origin_gets_cors_headers() {
    let app = cors_app();

    for origin in [FRONTEND, "https://app.example.com"] {
        let response = send(&app, origin_request(origin)).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
            origin
        );
        assert_eq!(
            response.headers()[header::ACCESS_CONTROL_EXPOSE_HEADERS],
            "x-request-id"
        );
        assert!(
            !response
                .headers()
                .contains_key(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
        );
    }
}

#[tokio::test]
async fn error_responses_to_an_allowed_origin_carry_cors_headers() {
    let app = cors_app();
    let request = Request::get("/nope")
        .header(header::ORIGIN, FRONTEND)
        .body(Body::empty())
        .unwrap();

    let response = send(&app, request).await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        FRONTEND
    );
}

#[tokio::test]
async fn disallowed_origin_gets_no_cors_headers() {
    let app = cors_app();

    for origin in ["https://evil.example.com", "http://localhost:3001", "null"] {
        let response = send(&app, origin_request(origin)).await;
        assert!(
            !response
                .headers()
                .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN),
            "{origin}"
        );
    }
}

#[tokio::test]
async fn preflight_from_an_allowed_origin_is_answered() {
    let app = cors_app();

    let response = send(&app, preflight(FRONTEND)).await;

    assert!(response.status().is_success());
    let headers = response.headers();
    assert_eq!(headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], FRONTEND);
    assert!(
        headers[header::ACCESS_CONTROL_ALLOW_METHODS]
            .to_str()
            .unwrap()
            .contains("POST")
    );
    assert!(
        headers[header::ACCESS_CONTROL_ALLOW_HEADERS]
            .to_str()
            .unwrap()
            .contains("content-type")
    );
}

#[tokio::test]
async fn preflight_from_a_disallowed_origin_gets_no_cors_headers() {
    let app = cors_app();

    let response = send(&app, preflight("https://evil.example.com")).await;

    assert!(
        !response
            .headers()
            .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
    );
}

#[tokio::test]
async fn no_configured_origins_means_no_cross_origin_access() {
    let app = app(&config(&[]));

    for request in [origin_request(FRONTEND), preflight(FRONTEND)] {
        let response = send(&app, request).await;
        assert!(
            !response
                .headers()
                .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        );
    }
}

#[tokio::test]
async fn health_endpoint_still_works_through_the_full_router() {
    let config = config(&[]);
    let app = bjj_backend::http::router(&config);

    let response = send(&app, get_request("/api/v1/health/live")).await;

    assert_eq!(response.status(), StatusCode::OK);
    request_id(response.headers());
    assert_eq!(json_body(response).await, json!({ "status": "ok" }));

    assert_problem(
        send(&app, get_request("/api/v1/unknown")).await,
        StatusCode::NOT_FOUND,
    )
    .await;
}
