//! Typed application configuration, built from environment variables in one place.
//!
//! This module is the only code that reads the process environment. Each concern has its own
//! section file (`http`, `telemetry`, `database`) and one field on [`AppConfig`].
//! Validation collects every problem so a misconfigured deployment sees all of them at once.
//! Messages name the variable and the expectation, never the offending value, because a value
//! may be a secret.

mod database;
mod http;
mod secret;
mod telemetry;

use std::{fmt, str::FromStr};

pub use bjj_observability::TelemetryConfig;
use tracing_subscriber::EnvFilter;

pub use database::DatabaseConfig;
pub use http::HttpConfig;
pub use secret::Secret;

const ENV_KEY: &str = "BJJ_ENV";
const LOG_FILTER_KEY: &str = "RUST_LOG";
const DEV_LOCAL_LOG_FILTER: &str = "debug,hyper=info,hyper_util=info,h2=info,reqwest=info,rustls=info,opentelemetry_sdk=info,opentelemetry_otlp=info";

/// The deployment environment the process runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Environment {
    DevLocal,
    DevCloud,
    Production,
}

impl Environment {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DevLocal => "dev-local",
            Self::DevCloud => "dev-cloud",
            Self::Production => "production",
        }
    }

    fn default_log_filter(self) -> &'static str {
        match self {
            // Debug for our code only; the HTTP and OpenTelemetry stacks are chatty at debug
            // and would drown the application's own lines.
            Self::DevLocal => DEV_LOCAL_LOG_FILTER,
            Self::DevCloud | Self::Production => "info",
        }
    }
}

impl FromStr for Environment {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "dev-local" => Ok(Self::DevLocal),
            "dev-cloud" => Ok(Self::DevCloud),
            "production" => Ok(Self::Production),
            _ => Err(()),
        }
    }
}

impl fmt::Display for Environment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug)]
pub struct AppConfig {
    pub environment: Environment,
    /// `tracing` filter directives; defaults to a level per environment.
    pub log_filter: String,
    pub http: HttpConfig,
    pub telemetry: TelemetryConfig,
    pub database: DatabaseConfig,
}

impl AppConfig {
    /// Loads configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Loads configuration from an arbitrary variable source (used by tests).
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let mut reader = Reader {
            lookup: &lookup,
            issues: Vec::new(),
        };

        let environment = reader.required_environment();
        let log_filter = reader.log_filter(environment);
        let http = HttpConfig::load(&mut reader);
        let database = DatabaseConfig::load(&mut reader, environment);
        let telemetry =
            environment.map(|environment| telemetry::load(&mut reader, environment, &log_filter));

        match (reader.issues.is_empty(), environment, database, telemetry) {
            (true, Some(environment), Some(database), Some(telemetry)) => Ok(Self {
                environment,
                log_filter,
                http,
                telemetry,
                database,
            }),
            _ => Err(ConfigError::new(reader.issues)),
        }
    }
}

/// Every problem found while loading configuration.
#[derive(Debug, thiserror::Error)]
#[error("invalid configuration: {}", .issues.join("; "))]
pub struct ConfigError {
    issues: Vec<String>,
}

impl ConfigError {
    fn new(issues: Vec<String>) -> Self {
        Self { issues }
    }

    pub fn issues(&self) -> &[String] {
        &self.issues
    }
}

/// Reads variables through a lookup function and accumulates validation issues.
struct Reader<'a> {
    lookup: &'a dyn Fn(&str) -> Option<String>,
    issues: Vec<String>,
}

impl Reader<'_> {
    /// Trimmed value; empty counts as unset.
    fn get(&self, key: &str) -> Option<String> {
        (self.lookup)(key)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    }

    fn fail(&mut self, key: &str, expectation: &str) {
        self.issues.push(format!("{key}: {expectation}"));
    }

    /// Parses `key`, using `default` when unset and recording an issue when malformed.
    fn parse_or<T: FromStr>(&mut self, key: &str, expectation: &str, default: T) -> T {
        match self.get(key) {
            None => default,
            Some(raw) => raw.parse().unwrap_or_else(|_| {
                self.fail(key, &format!("must be {expectation}"));
                default
            }),
        }
    }

    /// Parses a strictly positive number, using `default` when unset.
    fn positive_or<T: FromStr + Default + PartialEq>(&mut self, key: &str, default: T) -> T {
        let value = self.parse_or(key, "a positive integer", default);
        if value == T::default() {
            self.fail(key, "must be a positive integer");
        }
        value
    }

    fn required_environment(&mut self) -> Option<Environment> {
        let expectation = "must be one of dev-local, dev-cloud, production";
        match self.get(ENV_KEY) {
            None => {
                self.fail(ENV_KEY, &format!("is required and {expectation}"));
                None
            }
            Some(raw) => {
                let environment = raw.parse().ok();
                if environment.is_none() {
                    self.fail(ENV_KEY, expectation);
                }
                environment
            }
        }
    }

    fn log_filter(&mut self, environment: Option<Environment>) -> String {
        let default = environment.map_or("info", Environment::default_log_filter);
        match self.get(LOG_FILTER_KEY) {
            None => default.to_owned(),
            Some(raw) if EnvFilter::try_new(&raw).is_ok() => raw,
            Some(_) => {
                self.fail(LOG_FILTER_KEY, "must be valid tracing filter directives");
                default.to_owned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, time::Duration};

    use super::*;

    const DATABASE_URL: &str = "postgres://bjj_test:test-password-123@db.example.internal:5432/bjj";
    const CLOUD_DATABASE_URL: &str =
        "postgres://bjj_test:test-password-123@db.example.internal:5432/bjj?sslmode=require";

    /// Loads `vars` plus a valid `BJJ_DATABASE_URL` unless `vars` sets one.
    fn load(vars: &[(&str, &str)]) -> Result<AppConfig, ConfigError> {
        let mut vars: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let cloud = matches!(
            vars.get("BJJ_ENV").map(String::as_str),
            Some("dev-cloud" | "production")
        );
        vars.entry("BJJ_DATABASE_URL".to_owned())
            .or_insert_with(|| {
                if cloud {
                    CLOUD_DATABASE_URL.to_owned()
                } else {
                    DATABASE_URL.to_owned()
                }
            });
        AppConfig::from_lookup(|key| vars.get(key).cloned())
    }

    #[test]
    fn minimal_environment_uses_defaults() {
        let config = load(&[("BJJ_ENV", "dev-local")]).unwrap();

        assert_eq!(config.environment, Environment::DevLocal);
        assert_eq!(config.log_filter, DEV_LOCAL_LOG_FILTER);
        assert_eq!(config.http.bind_addr.to_string(), "127.0.0.1:8080");
        assert_eq!(config.http.request_timeout, Duration::from_secs(30));
        assert_eq!(config.http.max_body_bytes, 1024 * 1024);
        assert!(config.http.cors_allowed_origins.is_empty());
        assert_eq!(config.database.max_connections, 5);
    }

    #[test]
    fn every_environment_is_accepted_with_its_default_log_level() {
        for (name, environment, filter) in [
            ("dev-local", Environment::DevLocal, DEV_LOCAL_LOG_FILTER),
            ("dev-cloud", Environment::DevCloud, "info"),
            ("production", Environment::Production, "info"),
        ] {
            let config = load(&[("BJJ_ENV", name), ("OTEL_SDK_DISABLED", "true")]).unwrap();
            assert_eq!(config.environment, environment);
            assert_eq!(config.log_filter, filter);
            assert_eq!(environment.to_string(), name);
        }
    }

    #[test]
    fn explicit_values_override_defaults() {
        let config = load(&[
            ("BJJ_ENV", "production"),
            ("OTEL_SDK_DISABLED", "true"),
            ("RUST_LOG", "warn,bjj_backend=info"),
            ("BJJ_HTTP_BIND_ADDR", "0.0.0.0:9000"),
            ("BJJ_HTTP_REQUEST_TIMEOUT_SECS", "5"),
            ("BJJ_HTTP_MAX_BODY_BYTES", "2048"),
            (
                "BJJ_CORS_ALLOWED_ORIGINS",
                "http://localhost:3000, https://app.example.com",
            ),
        ])
        .unwrap();

        assert_eq!(config.log_filter, "warn,bjj_backend=info");
        assert_eq!(config.http.bind_addr.to_string(), "0.0.0.0:9000");
        assert_eq!(config.http.request_timeout, Duration::from_secs(5));
        assert_eq!(config.http.max_body_bytes, 2048);
        assert_eq!(config.http.cors_allowed_origins.len(), 2);
    }

    #[test]
    fn missing_environment_is_an_error() {
        let error = load(&[]).unwrap_err();

        assert_eq!(error.issues().len(), 1);
        assert!(error.to_string().contains("BJJ_ENV: is required"));
    }

    #[test]
    fn unknown_environment_is_an_error_that_does_not_echo_the_value() {
        let error = load(&[("BJJ_ENV", "staging-s3cret")]).unwrap_err();

        assert!(error.to_string().contains("BJJ_ENV"));
        assert!(!error.to_string().contains("staging-s3cret"));
    }

    #[test]
    fn all_problems_are_reported_together_without_echoing_values() {
        let error = load(&[
            ("BJJ_ENV", "dev-local"),
            ("BJJ_HTTP_BIND_ADDR", "leak-1"),
            ("BJJ_HTTP_REQUEST_TIMEOUT_SECS", "0"),
            ("BJJ_HTTP_MAX_BODY_BYTES", "leak-2"),
            ("BJJ_CORS_ALLOWED_ORIGINS", "*"),
            ("RUST_LOG", "leak-3=nope=bad"),
            (
                "BJJ_DATABASE_URL",
                "postgres://leak-4:leak-5@host:leak-6/db",
            ),
            ("BJJ_DATABASE_MAX_CONNECTIONS", "leak-7"),
        ])
        .unwrap_err();

        let message = error.to_string();
        for key in [
            "BJJ_HTTP_BIND_ADDR",
            "BJJ_HTTP_REQUEST_TIMEOUT_SECS",
            "BJJ_HTTP_MAX_BODY_BYTES",
            "BJJ_CORS_ALLOWED_ORIGINS",
            "RUST_LOG",
            "BJJ_DATABASE_URL",
            "BJJ_DATABASE_MAX_CONNECTIONS",
        ] {
            assert!(message.contains(key), "{key} missing from {message}");
        }
        assert!(!message.contains("leak-"));
    }

    #[test]
    fn database_url_is_required() {
        let vars = HashMap::from([("BJJ_ENV".to_owned(), "dev-local".to_owned())]);

        let error = AppConfig::from_lookup(|key| vars.get(key).cloned()).unwrap_err();

        assert_eq!(error.issues().len(), 1);
        assert!(error.to_string().contains("BJJ_DATABASE_URL: is required"));
    }

    #[test]
    fn malformed_database_url_is_rejected_without_echoing_any_part_of_it() {
        let url = "postgres://leaky-user:hunter2@leaky-host:not-a-port/leaky-db";

        let error = load(&[("BJJ_ENV", "dev-local"), ("BJJ_DATABASE_URL", url)]).unwrap_err();

        let message = error.to_string();
        assert!(message.contains("BJJ_DATABASE_URL"), "{message}");
        for part in ["leaky", "hunter2", "not-a-port"] {
            assert!(!message.contains(part), "{message} leaks {part}");
        }
    }

    #[test]
    fn cloud_database_url_requires_strict_sslmode_without_echoing_the_url() {
        for environment in ["dev-cloud", "production"] {
            let error = load(&[
                ("BJJ_ENV", environment),
                ("OTEL_SDK_DISABLED", "true"),
                ("BJJ_DATABASE_URL", DATABASE_URL),
            ])
            .unwrap_err();
            let message = error.to_string();
            assert!(message.contains("BJJ_DATABASE_URL"), "{message}");
            assert!(message.contains("sslmode=require"), "{message}");
            assert!(!message.contains("test-password-123"), "{message}");
            assert!(!message.contains("db.example.internal"), "{message}");
        }

        for mode in ["require", "verify-ca", "verify-full"] {
            let url = format!("{DATABASE_URL}?sslmode={mode}");
            load(&[
                ("BJJ_ENV", "production"),
                ("OTEL_SDK_DISABLED", "true"),
                ("BJJ_DATABASE_URL", &url),
            ])
            .unwrap_or_else(|error| panic!("{mode}: {error}"));
        }
    }

    #[test]
    fn cloud_database_url_must_not_point_at_a_local_host() {
        let error = load(&[
            ("BJJ_ENV", "production"),
            ("OTEL_SDK_DISABLED", "true"),
            (
                "BJJ_DATABASE_URL",
                "postgres://nobody:not-a-password@127.0.0.1:5432/bjj?sslmode=require",
            ),
        ])
        .unwrap_err();
        let message = error.to_string();
        assert!(message.contains("BJJ_DATABASE_URL"), "{message}");
        assert!(!message.contains("127.0.0.1"), "{message}");
        assert!(!message.contains("not-a-password"), "{message}");
    }

    #[test]
    fn cloud_database_url_rejects_the_connection_sqlx_would_open() {
        let rejected = [
            "postgres://nobody:not-a-password@db.example.internal:5432/bjj?sslmode=require&host=127.0.0.1",
            "postgres://nobody:not-a-password@db.example.internal:5432/bjj?sslmode=require&hostaddr=127.0.0.1",
            "postgres://nobody:not-a-password@db.example.internal:5432/bjj?sslmode=require&host=/var/run/postgresql",
            "postgres://nobody:not-a-password@db.example.internal:5432/bjj?sslmode=require&sslmode=disable",
            "postgres://nobody:not-a-password@db.example.internal:5432/bjj?sslmode=require&ssl-mode=disable",
            "postgres://nobody:not-a-password@[::ffff:127.0.0.1]:5432/bjj?sslmode=require",
            "postgres://nobody:not-a-password@db.example.internal:5432/bjj?sslmode=require&hostaddr=::ffff:127.0.0.1",
        ];
        for environment in ["dev-cloud", "production"] {
            for url in rejected {
                let error = load(&[
                    ("BJJ_ENV", environment),
                    ("OTEL_SDK_DISABLED", "true"),
                    ("BJJ_DATABASE_URL", url),
                ])
                .unwrap_err();
                let message = error.to_string();
                assert!(
                    message.contains("BJJ_DATABASE_URL"),
                    "{environment} {message}"
                );
                for leak in [
                    "not-a-password",
                    "127.0.0.1",
                    "db.example.internal",
                    "/var/run/postgresql",
                    "::ffff:127.0.0.1",
                ] {
                    assert!(!message.contains(leak), "{message} leaks {leak}");
                }
            }
        }
    }

    #[test]
    fn cloud_refuses_pghost_and_pghostaddr_when_they_would_override_the_url() {
        let error = load(&[
            ("BJJ_ENV", "production"),
            ("OTEL_SDK_DISABLED", "true"),
            ("BJJ_DATABASE_URL", CLOUD_DATABASE_URL),
            ("PGHOSTADDR", "203.0.113.10"),
        ])
        .unwrap_err();
        let message = error.to_string();
        assert!(message.contains("PGHOSTADDR"), "{message}");
        assert!(!message.contains("203.0.113.10"), "{message}");
        assert!(!message.contains("test-password-123"), "{message}");

        let error = load(&[
            ("BJJ_ENV", "dev-cloud"),
            ("OTEL_SDK_DISABLED", "true"),
            (
                "BJJ_DATABASE_URL",
                "postgres:///bjj?sslmode=require&host=db.example.internal",
            ),
            ("PGHOST", "127.0.0.1"),
        ]);
        // Query host names the connection host, so PGHOST does not change it.
        error.unwrap_or_else(|error| panic!("{error}"));

        let error = load(&[
            ("BJJ_ENV", "production"),
            ("OTEL_SDK_DISABLED", "true"),
            ("BJJ_DATABASE_URL", "postgres:///bjj?sslmode=require"),
            ("PGHOST", "db.example.internal"),
        ])
        .unwrap_err();
        let message = error.to_string();
        assert!(message.contains("PGHOST"), "{message}");
        assert!(!message.contains("db.example.internal"), "{message}");
        assert!(!message.contains("not-a-password"), "{message}");
    }

    #[test]
    fn cloud_refuses_pg_env_when_sqlx_ignores_a_case_variant_query_key() {
        for (environment, url, key, value) in [
            (
                "production",
                "postgres://nobody:not-a-password@db.example.internal:5432/bjj?sslmode=require&HOSTADDR=203.0.113.50",
                "PGHOSTADDR",
                "198.51.100.10",
            ),
            (
                "dev-cloud",
                "postgres://nobody:not-a-password@db.example.internal:5432/bjj?sslmode=require&Hostaddr=203.0.113.50",
                "PGHOSTADDR",
                "198.51.100.10",
            ),
            (
                "production",
                "postgres:///bjj?sslmode=require&HOST=db.example.internal",
                "PGHOST",
                "203.0.113.9",
            ),
        ] {
            let error = load(&[
                ("BJJ_ENV", environment),
                ("OTEL_SDK_DISABLED", "true"),
                ("BJJ_DATABASE_URL", url),
                (key, value),
            ])
            .unwrap_err();
            let message = error.to_string();
            assert!(message.contains(key), "{environment} {message}");
            for leak in [
                "not-a-password",
                "db.example.internal",
                "203.0.113.50",
                "203.0.113.9",
                "198.51.100.10",
            ] {
                assert!(!message.contains(leak), "{message} leaks {leak}");
            }
        }
    }

    #[test]
    fn database_pool_size_is_configurable_and_must_be_positive() {
        let config = load(&[
            ("BJJ_ENV", "dev-local"),
            ("BJJ_DATABASE_MAX_CONNECTIONS", "12"),
        ])
        .unwrap();
        assert_eq!(config.database.max_connections, 12);

        let error = load(&[
            ("BJJ_ENV", "dev-local"),
            ("BJJ_DATABASE_MAX_CONNECTIONS", "0"),
        ])
        .unwrap_err();
        assert!(error.to_string().contains("BJJ_DATABASE_MAX_CONNECTIONS"));
    }

    #[test]
    fn config_debug_output_never_contains_the_database_url_or_unrelated_environment() {
        let config = load(&[("BJJ_ENV", "dev-local"), ("BJJ_UNRELATED", "hunter2")]).unwrap();

        for output in [format!("{config:?}"), format!("{config:#?}")] {
            for secret in [
                "test-password-123",
                "bjj_test",
                "db.example.internal",
                "hunter2",
            ] {
                assert!(!output.contains(secret), "{output} leaks {secret}");
            }
            assert!(output.contains("<redacted>"), "{output}");
        }
    }
}
