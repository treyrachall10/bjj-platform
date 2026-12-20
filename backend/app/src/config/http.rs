use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

use axum::http::HeaderValue;
use url::{Host, Url};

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
                "entries must be origins like https://app.example.com (http or https, a host in \
                 canonical form, optional port; no path, query, credentials or wildcard)",
            ),
        }
    }
    origins
}

/// Parses one allowed CORS origin and returns its canonical form (`scheme://host[:port]`).
///
/// The `url` crate does the parsing; this function only decides what a CORS origin may be.
/// Because the WHATWG parser is lenient (it repairs backslashes, strips tabs, decodes
/// percent-encoding, applies IDNA and IPv4 shorthand), the input is also required to equal the
/// canonical origin it parsed to, so leniency cannot widen what is accepted. Only two
/// normalizations are allowed: letter case, and one optional trailing `/` or default port
/// (`:80` for http, `:443` for https). The stored value never has either.
fn parse_origin(entry: &str) -> Option<HeaderValue> {
    if entry
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | '*'))
    {
        return None;
    }

    let url = Url::parse(entry).ok()?;
    let default_port = match url.scheme() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let host_is_valid = match url.host()? {
        Host::Domain(domain) => is_hostname(domain),
        Host::Ipv4(_) | Host::Ipv6(_) => true,
    };
    if !host_is_valid
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || url.port() == Some(0)
    {
        return None;
    }

    let canonical = url.origin().ascii_serialization();
    let lowered = entry.to_ascii_lowercase();
    let lowered = lowered.strip_suffix('/').unwrap_or(&lowered);
    let with_default_port = format!("{canonical}:{default_port}");
    let is_canonical_input =
        lowered == canonical || (url.port().is_none() && lowered == with_default_port);

    if is_canonical_input {
        HeaderValue::from_str(&canonical).ok()
    } else {
        None
    }
}

/// The WHATWG parser accepts empty labels and edge hyphens; a CORS origin must not.
fn is_hostname(host: &str) -> bool {
    host.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

#[cfg(test)]
mod tests {
    use super::parse_origin;

    fn canonical(origin: &str) -> Option<String> {
        parse_origin(origin).map(|value| value.to_str().unwrap().to_owned())
    }

    #[test]
    fn accepts_plain_origins() {
        for origin in [
            "http://localhost:3000",
            "https://app.example.com",
            "http://127.0.0.1:3000",
            "http://[::1]:3000",
            "http://[::1]",
            "https://localhost",
            "http://my-host.example.com:65535",
        ] {
            assert_eq!(canonical(origin).as_deref(), Some(origin), "{origin}");
        }
    }

    #[test]
    fn stores_the_canonical_origin() {
        for (input, expected) in [
            ("HTTPS://App.Example.COM", "https://app.example.com"),
            ("https://app.example.com/", "https://app.example.com"),
            ("https://app.example.com:443", "https://app.example.com"),
            ("https://app.example.com:443/", "https://app.example.com"),
            ("http://localhost:80", "http://localhost"),
            ("HTTP://LOCALHOST:3000/", "http://localhost:3000"),
            ("http://[::FFFF:1]:8080", "http://[::ffff:1]:8080"),
            ("https://example.com:80", "https://example.com:80"),
            ("http://example.com:443", "http://example.com:443"),
        ] {
            assert_eq!(canonical(input).as_deref(), Some(expected), "{input}");
        }
    }

    #[test]
    fn rejects_everything_else() {
        for origin in [
            "*",
            "localhost:3000",
            "ftp://example.com",
            "https://",
            "https://example.com/path",
            "https://user@example.com",
            "https://*.example.com",
            "https://example.com?x=1",
            "http://:",
            "https://::::",
            "http://:3000",
            "http://localhost:",
            "http://localhost:0",
            "http://localhost:65536",
            "http://localhost:+80",
            "http://localhost:80:80",
            "http://a..b",
            "http://.example.com",
            "http://-a.example.com",
            "http://[::1",
            "http://[zz]:3000",
            "http://[::1]3000",
            "http://[::1]:",
        ] {
            assert!(parse_origin(origin).is_none(), "{origin}");
        }
    }

    #[test]
    fn rejects_empty_and_non_http_schemes() {
        for origin in [
            "",
            "/",
            "http",
            "javascript:alert(1)",
            "data:text/plain,x",
            "file:///etc/passwd",
            "ws://example.com",
            "null",
        ] {
            assert!(parse_origin(origin).is_none(), "{origin:?}");
        }
    }

    #[test]
    fn rejects_userinfo_path_query_fragment_and_wildcards() {
        for origin in [
            "http://user:pw@example.com",
            "http://:@example.com",
            "http://@example.com",
            "https://example.com//",
            "https://example.com/.",
            "https://example.com/%2e",
            "https://example.com/#",
            "https://example.com#frag",
            "https://example.com?",
            "https://example.com/?",
            "http://*",
            "http://example.*",
            "https://example.com:*",
        ] {
            assert!(parse_origin(origin).is_none(), "{origin}");
        }
    }

    #[test]
    fn rejects_whitespace_control_characters_and_backslashes() {
        for origin in [
            "http://exa\tmple.com",
            "http://example.com\n",
            "ht\ttp://example.com",
            "http://exam\nple.com:3000",
            "http://example.com\r",
            "http://exa mple.com",
            "http://example.com\u{0}",
            "http://example.com\u{7f}",
            "http://example.com\u{a0}",
            "http:\\\\example.com",
            "http://example.com\\",
            "http://example.com:3000\\path",
            "http:/\\example.com",
        ] {
            assert!(parse_origin(origin).is_none(), "{origin:?}");
        }
    }

    #[test]
    fn rejects_forms_the_url_parser_repairs() {
        for origin in [
            "http:example.com",
            "http:/example.com",
            "http:///example.com",
            "https:example.com:3000",
            "HTTP:EXAMPLE.COM",
        ] {
            assert!(parse_origin(origin).is_none(), "{origin}");
        }
    }

    #[test]
    fn rejects_hosts_the_url_parser_rewrites() {
        for origin in [
            // IPv4 shorthand, hex, octal and decimal forms
            "http://127.1",
            "http://0x7f.0.0.1",
            "http://0177.0.0.1",
            "http://2130706433",
            "http://127.0.0.1.",
            // IDNA / punycode normalization
            "http://b\u{fc}cher.example",
            "http://\u{ff45}xample.com",
            "http://EXAMPLE\u{3002}com",
            // percent-encoding in the host
            "http://exa%6dple.com",
            "http://%41.example.com",
            // non-canonical IPv6 spellings
            "http://[0:0:0:0:0:0:0:1]",
            "http://[::0001]:3000",
            "http://[::ffff:127.0.0.1]",
            // non-canonical ports
            "http://example.com:0080",
            "http://example.com:00080",
            "https://example.com:0443",
            "http://example.com::80",
        ] {
            assert!(parse_origin(origin).is_none(), "{origin:?}");
        }
    }
}
