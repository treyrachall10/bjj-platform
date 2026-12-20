//! Version 1 of the public API, served under [`PREFIX`].

use axum::Router;

use super::health;

pub const PREFIX: &str = "/api/v1";

/// Platform routes plus the routes of every business module.
pub fn router() -> Router {
    Router::new()
        .nest("/health", health::router())
        .merge(bjj_account::routes())
        .merge(bjj_gym::routes())
        .merge(bjj_class_footage::routes())
        .merge(bjj_personal_roll::routes())
}
