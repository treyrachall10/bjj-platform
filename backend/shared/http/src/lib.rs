//! HTTP presentation helpers shared by every module: the RFC 9457 error body, the request id and
//! the middleware that guarantees every error response is `application/problem+json`.
//!
//! Only presentation code depends on this crate. Application and domain code return typed errors
//! of their own; a presentation layer maps them to [`ProblemDetails`] (see the crate-level
//! pattern below). There is deliberately no catch-all error enum here.
//!
//! # Mapping errors in a module
//!
//! ```
//! use axum::{http::StatusCode, response::{IntoResponse, Response}};
//! use bjj_http::ProblemDetails;
//!
//! enum GymError { NotFound, NameTaken }
//!
//! impl IntoResponse for GymError {
//!     fn into_response(self) -> Response {
//!         match self {
//!             Self::NotFound => ProblemDetails::new(StatusCode::NOT_FOUND),
//!             Self::NameTaken => ProblemDetails::new(StatusCode::CONFLICT)
//!                 .with_detail("A gym with this name already exists."),
//!         }
//!         .into_response()
//!     }
//! }
//! ```
//!
//! `instance` is filled in by [`problem_responses`], which also replaces the body of any error
//! response the framework or a middleware layer produced without a problem body (unmatched route,
//! wrong method, extractor rejection, timeout, body limit, panic).

mod middleware;
mod problem;
mod request_id;

pub use middleware::problem_responses;
pub use problem::{PROBLEM_JSON, ProblemDetails};
pub use request_id::{MakeUuidRequestId, REQUEST_ID_HEADER, discard_client_request_id};
