use std::net::IpAddr;

use bjj_postgres::DatabaseUrl;
use url::{Host, Url};

use super::{Environment, Reader, Secret};

const URL_KEY: &str = "BJJ_DATABASE_URL";
const MAX_CONNECTIONS_KEY: &str = "BJJ_DATABASE_MAX_CONNECTIONS";
const DEFAULT_MAX_CONNECTIONS: u32 = 5;
/// libpq modes that refuse a plaintext fallback. `prefer` (the SQLx default) and weaker modes
/// may still connect without TLS.
const CLOUD_SSL_MODES: [&str; 3] = ["require", "verify-ca", "verify-full"];

/// PostgreSQL settings. The URL carries the password, so it is a [`Secret`], and it is parsed
/// here so the pool can be opened later without a failure path.
#[derive(Debug)]
pub struct DatabaseConfig {
    pub url: Secret<DatabaseUrl>,
    /// Pool size. Conservative default; pool tuning is deferred.
    pub max_connections: u32,
}

impl DatabaseConfig {
    pub(super) fn load(reader: &mut Reader<'_>, environment: Option<Environment>) -> Option<Self> {
        let url = match reader.get(URL_KEY) {
            None => {
                reader.fail(URL_KEY, "is required and must be a PostgreSQL URL");
                None
            }
            Some(raw) => match DatabaseUrl::parse(&raw) {
                Ok(url) => {
                    if let Some(environment) = environment {
                        validate_cloud_url(reader, environment, &raw);
                    }
                    Some(url)
                }
                Err(_) => {
                    reader.fail(
                        URL_KEY,
                        "must be a valid PostgreSQL URL such as postgres://user:password@host:5432/database",
                    );
                    None
                }
            },
        };
        let max_connections = reader.positive_or(MAX_CONNECTIONS_KEY, DEFAULT_MAX_CONNECTIONS);
        url.map(|url| Self {
            url: Secret::new(url),
            max_connections,
        })
    }
}

/// In dev-cloud and production the URL must require TLS and must not point at a local database.
/// Messages name the variable and the rule; they never include any part of the URL.
fn validate_cloud_url(reader: &mut Reader<'_>, environment: Environment, raw: &str) {
    if environment == Environment::DevLocal {
        return;
    }
    if !cloud_ssl_mode_is_strict(raw) {
        reader.fail(
            URL_KEY,
            &format!(
                "in {environment} must set sslmode=require, sslmode=verify-ca, or sslmode=verify-full"
            ),
        );
    }
    if cloud_host_is_local(raw) {
        reader.fail(
            URL_KEY,
            &format!("in {environment} must not point at a local or loopback database host"),
        );
    }
}

fn cloud_ssl_mode_is_strict(raw: &str) -> bool {
    let Some(mode) = query_param(raw, "sslmode") else {
        return false;
    };
    CLOUD_SSL_MODES
        .iter()
        .any(|allowed| mode.eq_ignore_ascii_case(allowed))
}

fn cloud_host_is_local(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    match url.host() {
        Some(Host::Domain(domain)) => {
            let host = domain.trim_end_matches('.').to_ascii_lowercase();
            host == "localhost"
                || host.ends_with(".localhost")
                || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
        }
        Some(Host::Ipv4(ip)) => IpAddr::V4(ip).is_loopback(),
        Some(Host::Ipv6(ip)) => IpAddr::V6(ip).is_loopback(),
        None => false,
    }
}

fn query_param(raw: &str, name: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    url.query_pairs()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.into_owned())
}

#[cfg(test)]
mod tests {
    use super::{cloud_host_is_local, cloud_ssl_mode_is_strict};

    #[test]
    fn strict_ssl_modes_are_accepted() {
        for mode in ["require", "VERIFY-CA", "verify-full"] {
            let url = format!("postgres://u:p@db.example.internal:5432/bjj?sslmode={mode}");
            assert!(cloud_ssl_mode_is_strict(&url), "{mode}");
        }
    }

    #[test]
    fn missing_or_weak_ssl_modes_are_rejected() {
        for url in [
            "postgres://u:p@db.example.internal:5432/bjj",
            "postgres://u:p@db.example.internal:5432/bjj?sslmode=prefer",
            "postgres://u:p@db.example.internal:5432/bjj?sslmode=allow",
            "postgres://u:p@db.example.internal:5432/bjj?sslmode=disable",
        ] {
            assert!(!cloud_ssl_mode_is_strict(url), "{url}");
        }
    }

    #[test]
    fn loopback_and_localhost_are_local_hosts() {
        for url in [
            "postgres://u:p@127.0.0.1:5432/bjj",
            "postgres://u:p@localhost:5432/bjj",
            "postgres://u:p@[::1]:5432/bjj",
        ] {
            assert!(cloud_host_is_local(url), "{url}");
        }
        assert!(!cloud_host_is_local(
            "postgres://u:p@db.example.internal:5432/bjj?sslmode=require"
        ));
    }
}
