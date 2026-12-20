use axum::{
    body::{Body, to_bytes},
    extract::Request,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::Next,
    response::Response,
};
use tracing::{debug, error};

use crate::{
    problem::{PROBLEM_JSON, ProblemDetails},
    request_id::REQUEST_ID_HEADER,
};

/// Plain-text error bodies longer than this are not used as `detail`.
const MAX_PLAIN_DETAIL_BYTES: usize = 512;

/// Makes every 4xx and 5xx response an `application/problem+json` body with an `instance`.
///
/// Must sit inside the request-id and tracing layers, so the id is on the request and its log
/// events carry the request span, and outside every layer whose errors it should normalize
/// (panic catching, timeout, body limit).
///
/// - A [`ProblemDetails`] returned by a handler gets its `instance`; its `detail` is replaced for
///   5xx statuses.
/// - Any other 5xx response is replaced by the generic problem for its status, whatever its
///   content type or body, so a server error can never carry internals.
/// - A 4xx response with no content type or `text/plain` (axum's 404, 405 and extractor
///   rejections, and the timeout and body-limit layers) becomes a problem for its status. A
///   short plain-text body is kept as `detail`, because axum's rejection texts describe the
///   client's own input.
/// - Any other 4xx response (a handler that deliberately returns JSON, for example) is left
///   untouched.
///
/// 5xx responses are logged at ERROR with the request id; 4xx at DEBUG. Request data is never
/// logged.
pub async fn problem_responses(request: Request, next: Next) -> Response {
    let request_id = request
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let method = request.method().clone();

    let (mut parts, body) = next.run(request).await.into_parts();
    let status = parts.status;
    if !(status.is_client_error() || status.is_server_error()) {
        return Response::from_parts(parts, body);
    }

    let problem = match parts.extensions.remove::<ProblemDetails>() {
        Some(problem) => problem,
        None if status.is_server_error() => ProblemDetails::new(status),
        None if is_framework_error(&parts.headers) => problem_for(status, body).await,
        None => return Response::from_parts(parts, body),
    };
    let problem = problem
        .into_server_safe()
        .with_instance(request_id.as_deref().map(|id| format!("urn:uuid:{id}")));

    if status.is_server_error() {
        error!(request_id, %method, status = status.as_u16(), "request failed with a server error");
    } else {
        debug!(request_id, %method, status = status.as_u16(), "request rejected");
    }

    // Headers set by the producer (such as `Allow` on a 405) are kept; only the body changes.
    parts.headers.remove(header::CONTENT_LENGTH);
    parts
        .headers
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(PROBLEM_JSON));
    Response::from_parts(parts, Body::from(problem.json()))
}

fn is_framework_error(headers: &HeaderMap) -> bool {
    match headers.get(header::CONTENT_TYPE) {
        None => true,
        Some(value) => value
            .to_str()
            .is_ok_and(|value| value.starts_with("text/plain")),
    }
}

async fn problem_for(status: StatusCode, body: Body) -> ProblemDetails {
    let problem = ProblemDetails::new(status);
    match plain_text_body(body).await {
        Some(text) => problem.with_detail(text),
        None => problem,
    }
}

async fn plain_text_body(body: Body) -> Option<String> {
    let bytes = to_bytes(body, MAX_PLAIN_DETAIL_BYTES).await.ok()?;
    let text = String::from_utf8(bytes.to_vec()).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use axum::{
        Json, Router, http::StatusCode, middleware::from_fn, response::IntoResponse, routing::get,
    };
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;

    fn app() -> Router {
        Router::new()
            .route(
                "/json-error",
                get(|| async { (StatusCode::BAD_REQUEST, Json(json!({ "error": "custom" }))) }),
            )
            .route(
                "/text-4xx",
                get(|| async { (StatusCode::BAD_REQUEST, "name is required") }),
            )
            .route(
                "/text-5xx",
                get(|| async { (StatusCode::BAD_GATEWAY, "upstream at 10.0.0.7 refused") }),
            )
            .route(
                "/json-5xx",
                get(|| async {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "error": "postgres://u:pw@db" })),
                    )
                }),
            )
            .route(
                "/long-4xx",
                get(|| async {
                    (
                        StatusCode::BAD_REQUEST,
                        "x".repeat(MAX_PLAIN_DETAIL_BYTES + 1),
                    )
                }),
            )
            .route(
                "/redirect",
                get(|| async { StatusCode::FOUND.into_response() }),
            )
            .layer(from_fn(problem_responses))
    }

    async fn get_json(path: &str) -> (StatusCode, Option<String>, Value) {
        let response = app()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .map(|v| v.to_str().unwrap().to_owned());
        let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
        (
            status,
            content_type,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    #[tokio::test]
    async fn json_error_responses_are_left_untouched() {
        let (status, content_type, body) = get_json("/json-error").await;

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(content_type.as_deref(), Some("application/json"));
        assert_eq!(body, json!({ "error": "custom" }));
    }

    #[tokio::test]
    async fn server_errors_with_any_content_type_become_the_generic_problem() {
        let (status, content_type, body) = get_json("/json-5xx").await;

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(content_type.as_deref(), Some(PROBLEM_JSON));
        assert_eq!(body["detail"], "An unexpected error occurred.");
        assert!(!body.to_string().contains("postgres"));
    }

    #[tokio::test]
    async fn short_plain_text_client_errors_become_the_detail() {
        let (_, content_type, body) = get_json("/text-4xx").await;

        assert_eq!(content_type.as_deref(), Some(PROBLEM_JSON));
        assert_eq!(body["detail"], "name is required");
    }

    #[tokio::test]
    async fn plain_text_server_errors_never_reach_the_client() {
        let (status, _, body) = get_json("/text-5xx").await;

        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(body["detail"], "An unexpected error occurred.");
        assert!(!body.to_string().contains("10.0.0.7"));
    }

    #[tokio::test]
    async fn long_plain_text_falls_back_to_the_generic_detail() {
        let (_, _, body) = get_json("/long-4xx").await;

        assert_eq!(body["detail"], "The request is malformed or invalid.");
    }

    #[tokio::test]
    async fn non_error_responses_are_untouched() {
        let (status, content_type, _) = get_json("/redirect").await;

        assert_eq!(status, StatusCode::FOUND);
        assert_eq!(content_type, None);
    }
}
