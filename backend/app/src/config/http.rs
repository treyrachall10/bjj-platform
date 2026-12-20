use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

use axum::http::HeaderValue;

use super::Reader;

/// HTTP server settings. Middleware (M1-03) consumes the limits and CORS origins; this slice
/// only parses and validates them.
#[derive(Debug)]
pub struct HttpConfig {
    pub bind_addr: SocketAddr,
    pub request_timeout: Duration,
    pub max_body_bytes: usize,
    /// Trusted frontend origins. Empty means no cross-origin access is allowed.
    pub cors_allowed_origins: Vec<HeaderValue>,
}

const DEFAULT_BIND_ADDR: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);
const DEFAULT_REQUEST_TIMEOUT_SECS: u64 = 30;
const DEFAULT_MAX_BODY_BYTES: usize = 1024 * 1024;

impl HttpConfig {
    pub(super) fn load(reader: &mut Reader<'_>) -> Self {
        Self {
            bind_addr: reader.parse_or(
                "BJJ_HTTP_BIND_ADDR",
                "a socket address such as 127.0.0.1:8080",
                DEFAULT_BIND_ADDR,
            ),
            request_timeout: Duration::from_secs(reader.positive_or(
                "BJJ_HTTP_REQUEST_TIMEOUT_SECS",
                DEFAULT_REQUEST_TIMEOUT_SECS,
            )),
            max_body_bytes: reader.positive_or("BJJ_HTTP_MAX_BODY_BYTES", DEFAULT_MAX_BODY_BYTES),
            cors_allowed_origins: load_origins(reader),
        }
    }
}

fn load_origins(reader: &mut Reader<'_>) -> Vec<HeaderValue> {
    const KEY: &str = "BJJ_CORS_ALLOWED_ORIGINS";
    let Some(raw) = reader.get(KEY) else {
        return Vec::new();
    };

    let mut origins = Vec::new();
    for entry in raw.split(',').map(str::trim).filter(|e| !e.is_empty()) {
        match parse_origin(entry) {
            Some(origin) => origins.push(origin),
            None => reader.fail(
                KEY,
                "entries must be origins like https://app.example.com (scheme, host and optional \
                 port; no path, wildcard or credentials)",
            ),
        }
    }
    origins
}

fn parse_origin(entry: &str) -> Option<HeaderValue> {
    let (scheme, authority) = entry.split_once("://")?;
    let valid_authority = !authority.is_empty()
        && authority
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'));
    if !matches!(scheme, "http" | "https") || !valid_authority {
        return None;
    }
    HeaderValue::from_str(entry).ok()
}

#[cfg(test)]
mod tests {
    use super::parse_origin;

    #[test]
    fn accepts_plain_origins() {
        for origin in [
            "http://localhost:3000",
            "https://app.example.com",
            "http://127.0.0.1:3000",
            "http://[::1]:3000",
        ] {
            assert!(parse_origin(origin).is_some(), "{origin}");
        }
    }

    #[test]
    fn rejects_everything_else() {
        for origin in [
            "*",
            "localhost:3000",
            "ftp://example.com",
            "https://",
            "https://example.com/",
            "https://example.com/path",
            "https://user@example.com",
            "https://*.example.com",
            "https://example.com?x=1",
        ] {
            assert!(parse_origin(origin).is_none(), "{origin}");
        }
    }
}
