use axum::{
    body::Body,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Serialize, Serializer};

pub const PROBLEM_JSON: &str = "application/problem+json";

/// RFC 9457 Problem Details body.
///
/// All five members are always serialized. `type` is always `about:blank` because no problem-type
/// catalog is decided. `instance` is `urn:uuid:<request id>` once [`crate::problem_responses`]
/// has seen the response, so a reported error can be correlated with the request that produced it.
///
/// For 5xx statuses `detail` is replaced by a fixed text in `problem_responses`, so internals
/// cannot leak through a server error.
#[derive(Clone, Debug, Serialize)]
pub struct ProblemDetails {
    #[serde(rename = "type")]
    type_uri: &'static str,
    title: String,
    #[serde(serialize_with = "serialize_status")]
    status: StatusCode,
    detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    instance: Option<String>,
}

fn serialize_status<S: Serializer>(status: &StatusCode, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_u16(status.as_u16())
}

impl ProblemDetails {
    /// A problem for `status`, titled with the status reason phrase and with a generic detail.
    pub fn new(status: StatusCode) -> Self {
        Self {
            type_uri: "about:blank",
            title: status.canonical_reason().unwrap_or("Error").to_owned(),
            status,
            detail: default_detail(status).to_owned(),
            instance: None,
        }
    }

    /// Replaces the generic detail. Ignored for 5xx statuses (see the type documentation).
    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub(crate) fn with_instance(mut self, instance: Option<String>) -> Self {
        self.instance = instance;
        self
    }

    pub(crate) fn into_server_safe(mut self) -> Self {
        if self.status.is_server_error() {
            default_detail(self.status).clone_into(&mut self.detail);
        }
        self
    }

    pub(crate) fn json(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    fn render(&self) -> Response {
        let mut response = Response::new(Body::from(self.json()));
        *response.status_mut() = self.status;
        response
            .headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static(PROBLEM_JSON));
        response
    }
}

impl IntoResponse for ProblemDetails {
    /// Renders the problem and keeps a copy on the response so [`crate::problem_responses`] can
    /// add `instance` and apply the 5xx detail rule.
    fn into_response(self) -> Response {
        let mut response = self.render();
        response.extensions_mut().insert(self);
        response
    }
}

/// Fixed, client-safe text for a status. Never contains request data or internals.
pub(crate) fn default_detail(status: StatusCode) -> &'static str {
    match status {
        StatusCode::BAD_REQUEST => "The request is malformed or invalid.",
        StatusCode::NOT_FOUND => "The requested resource was not found.",
        StatusCode::METHOD_NOT_ALLOWED => "The method is not allowed for the requested resource.",
        StatusCode::PAYLOAD_TOO_LARGE => "The request body exceeds the maximum allowed size.",
        StatusCode::UNSUPPORTED_MEDIA_TYPE => "The request content type is not supported.",
        StatusCode::UNPROCESSABLE_ENTITY => "The request body could not be processed.",
        StatusCode::SERVICE_UNAVAILABLE => "The service is temporarily unavailable.",
        StatusCode::GATEWAY_TIMEOUT => "The request did not complete within the allowed time.",
        status if status.is_server_error() => "An unexpected error occurred.",
        _ => "The request could not be fulfilled.",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn serializes_all_five_members_with_the_rfc_names() {
        let problem = ProblemDetails::new(StatusCode::CONFLICT)
            .with_detail("A gym with this name already exists.")
            .with_instance(Some("urn:uuid:abc".to_owned()));

        assert_eq!(
            serde_json::to_value(&problem).unwrap(),
            json!({
                "type": "about:blank",
                "title": "Conflict",
                "status": 409,
                "detail": "A gym with this name already exists.",
                "instance": "urn:uuid:abc",
            })
        );
    }

    #[test]
    fn response_has_problem_json_content_type_and_matching_status() {
        let response = ProblemDetails::new(StatusCode::NOT_FOUND).into_response();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(response.headers()[header::CONTENT_TYPE], PROBLEM_JSON);
    }

    #[test]
    fn server_errors_lose_custom_detail() {
        let problem = ProblemDetails::new(StatusCode::INTERNAL_SERVER_ERROR)
            .with_detail("connection refused: postgres://user:pw@db")
            .into_server_safe();

        assert_eq!(problem.detail, "An unexpected error occurred.");
    }

    #[test]
    fn client_errors_keep_custom_detail() {
        let problem = ProblemDetails::new(StatusCode::BAD_REQUEST)
            .with_detail("name must not be empty")
            .into_server_safe();

        assert_eq!(problem.detail, "name must not be empty");
    }
}
