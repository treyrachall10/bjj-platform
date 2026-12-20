//! Process-wide panic reporting.

use std::{any::Any, panic};

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use bjj_http::ProblemDetails;
use tracing::error;

/// Response for a request whose handler panicked: a generic 500 problem.
///
/// Used instead of `tower-http`'s default, which logs the panic payload at ERROR and so could
/// write request data to the logs. The panic itself is logged by [`install_panic_hook`].
pub fn panic_response(_payload: Box<dyn Any + Send + 'static>) -> Response {
    ProblemDetails::new(StatusCode::INTERNAL_SERVER_ERROR).into_response()
}

/// Replaces the default panic hook so a panic is logged through `tracing` at ERROR with its
/// source location and without its payload.
///
/// The default hook prints the panic message to stderr. A formatted message can embed request
/// data, so only a message that is a compile-time string literal (it cannot contain runtime
/// data) is logged. The request that panicked gets a generic 500 problem from the middleware
/// stack, which logs the failure again with the request id.
pub fn install_panic_hook() {
    panic::set_hook(Box::new(|info| {
        let (file, line) = info.location().map_or(("<unknown>", 0), |location| {
            (location.file(), location.line())
        });
        let message = info
            .payload()
            .downcast_ref::<&'static str>()
            .copied()
            .unwrap_or("message withheld");
        error!(file, line, panic.message = message, "panic");
    }));
}
