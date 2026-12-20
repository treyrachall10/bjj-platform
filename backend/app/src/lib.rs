//! BJJ Platform backend: composition root of the modular monolith.
//!
//! The binary in `main.rs` is a thin entry point; everything it uses lives here so integration
//! tests can exercise it.

pub mod composition;
pub mod config;
pub mod http;
pub mod logging;
pub mod server;
