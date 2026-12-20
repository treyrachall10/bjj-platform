//! Personal Roll Footage Management business module.
//!
//! Owns the PostgreSQL schema `personal_roll` exclusively. No other module reads or writes it.
//! Layer directories (presentation, application, domain, infrastructure) are added when the
//! module has code that belongs in them.

use axum::Router;

/// HTTP routes of this module, merged under `/api/v1` by the composition root.
pub fn routes() -> Router {
    Router::new()
}
