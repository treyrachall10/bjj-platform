use std::net::IpAddr;

use bjj_postgres::{DatabaseUrl, SqlxTarget};

use super::{Environment, Reader, Secret};

const URL_KEY: &str = "BJJ_DATABASE_URL";
const MAX_CONNECTIONS_KEY: &str = "BJJ_DATABASE_MAX_CONNECTIONS";
const PGHOST_KEY: &str = "PGHOST";
const PGHOSTADDR_KEY: &str = "PGHOSTADDR";
const DEFAULT_MAX_CONNECTIONS: u32 = 5;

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
                        validate_cloud_url(reader, environment, &raw, &url);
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

/// In dev-cloud and production the connection SQLx will open must require TLS and must not
/// target a local database. Messages name the variable and the rule; they never include any
/// part of the URL.
fn validate_cloud_url(
    reader: &mut Reader<'_>,
    environment: Environment,
    raw: &str,
    url: &DatabaseUrl,
) {
    if environment == Environment::DevLocal {
        return;
    }
    if !url.ssl_mode_requires_tls() {
        reader.fail(
            URL_KEY,
            &format!(
                "in {environment} must set sslmode=require, sslmode=verify-ca, or sslmode=verify-full"
            ),
        );
    }

    let pghost = reader.get(PGHOST_KEY);
    let pghostaddr = reader.get(PGHOSTADDR_KEY);
    let Ok(url_only) = DatabaseUrl::url_only_target(raw) else {
        return;
    };
    let Ok(effective) =
        DatabaseUrl::target_with_pg_env(raw, pghost.as_deref(), pghostaddr.as_deref())
    else {
        return;
    };

    if target_is_local(&url_only) || target_is_local(&effective) {
        reader.fail(
            URL_KEY,
            &format!(
                "in {environment} must not point at a local, loopback, or unix-socket database host"
            ),
        );
    }

    // Compare the URL-only SQLx connection with the connection that includes each process
    // value. A case-variant query key that SQLx ignores does not count as an override.
    if let Some(pghost) = pghost.as_deref()
        && DatabaseUrl::target_with_pg_env(raw, Some(pghost), None)
            .is_ok_and(|with_host| with_host != url_only)
    {
        reader.fail(
            PGHOST_KEY,
            &format!("in {environment} must not change the database host away from {URL_KEY}"),
        );
    }
    if let Some(pghostaddr) = pghostaddr.as_deref()
        && DatabaseUrl::target_with_pg_env(raw, None, Some(pghostaddr))
            .is_ok_and(|with_addr| with_addr != url_only)
    {
        reader.fail(
            PGHOSTADDR_KEY,
            &format!("in {environment} must not change the database address away from {URL_KEY}"),
        );
    }
}

fn target_is_local(target: &SqlxTarget) -> bool {
    target.socket().is_some()
        || host_is_local(target.host())
        || target.hostaddr().is_some_and(ip_is_local)
}

fn host_is_local(host: &str) -> bool {
    let host = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    host == "localhost"
        || host.ends_with(".localhost")
        || host.starts_with('/')
        || host.parse::<IpAddr>().is_ok_and(ip_is_local)
}

fn ip_is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

#[cfg(test)]
mod tests {
    use bjj_postgres::DatabaseUrl;

    use super::{host_is_local, ip_is_local};

    #[test]
    fn sqlx_final_ssl_mode_requires_tls_only_for_strict_modes() {
        for mode in ["require", "verify-ca", "verify-full"] {
            let url = DatabaseUrl::parse(&format!(
                "postgres://u:p@db.example.internal:5432/bjj?sslmode={mode}"
            ))
            .unwrap();
            assert!(url.ssl_mode_requires_tls(), "{mode}");
        }
        for url in [
            "postgres://u:p@db.example.internal:5432/bjj",
            "postgres://u:p@db.example.internal:5432/bjj?sslmode=prefer",
            "postgres://u:p@db.example.internal:5432/bjj?sslmode=require&sslmode=disable",
            "postgres://u:p@db.example.internal:5432/bjj?sslmode=require&ssl-mode=disable",
        ] {
            assert!(
                !DatabaseUrl::parse(url).unwrap().ssl_mode_requires_tls(),
                "{url}"
            );
        }
    }

    #[test]
    fn sqlx_effective_host_covers_query_overrides_socket_and_mapped_loopback() {
        let query_host = DatabaseUrl::parse(
            "postgres://u:p@db.example.internal:5432/bjj?sslmode=require&host=127.0.0.1",
        )
        .unwrap();
        assert!(host_is_local(query_host.host()), "{}", query_host.host());

        let hostaddr = DatabaseUrl::parse(
            "postgres://u:p@db.example.internal:5432/bjj?sslmode=require&hostaddr=127.0.0.1",
        )
        .unwrap();
        assert_eq!(
            hostaddr.hostaddr(),
            Some("127.0.0.1".parse().unwrap()),
            "{:?}",
            hostaddr.hostaddr()
        );

        let socket = DatabaseUrl::parse(
            "postgres://u:p@db.example.internal:5432/bjj?sslmode=require&host=/var/run/postgresql",
        )
        .unwrap();
        assert!(socket.socket().is_some(), "{}", socket.host());

        assert!(host_is_local("::ffff:127.0.0.1"));
        assert!(ip_is_local("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!host_is_local("db.example.internal"));
    }

    #[test]
    fn case_variant_query_keys_do_not_override_process_pg_env() {
        let hostaddr_url =
            "postgres://u:p@db.example.internal:5432/bjj?sslmode=require&HOSTADDR=203.0.113.50";
        let url_only = DatabaseUrl::url_only_target(hostaddr_url).unwrap();
        assert_eq!(url_only.hostaddr(), None);
        let with_addr =
            DatabaseUrl::target_with_pg_env(hostaddr_url, None, Some("198.51.100.10")).unwrap();
        assert_eq!(with_addr.hostaddr(), Some("198.51.100.10".parse().unwrap()));
        assert_ne!(with_addr, url_only);

        let host_url = "postgres:///bjj?sslmode=require&HOST=db.example.internal";
        let url_only = DatabaseUrl::url_only_target(host_url).unwrap();
        assert_ne!(url_only.host(), "db.example.internal");
        let with_host =
            DatabaseUrl::target_with_pg_env(host_url, Some("203.0.113.9"), None).unwrap();
        assert_eq!(with_host.host(), "203.0.113.9");
        assert_ne!(with_host, url_only);
    }
}
