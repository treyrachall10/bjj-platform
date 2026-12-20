//! Typed application configuration, built from environment variables in one place.
//!
//! This module is the only code that reads the process environment. Each concern has its own
//! section file (`http`, `telemetry`, later `database`) and one field on [`AppConfig`].
//! Validation collects every problem so a misconfigured deployment sees all of them at once.
//! Messages name the variable and the expectation, never the offending value, because a value
//! may be a secret.

mod http;
mod secret;
mod telemetry;

use std::{fmt, str::FromStr};

pub use bjj_observability::TelemetryConfig;
use tracing_subscriber::EnvFilter;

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
        let telemetry =
            environment.map(|environment| telemetry::load(&mut reader, environment, &log_filter));

        match (environment, telemetry) {
            (Some(environment), Some(telemetry)) if reader.issues.is_empty() => Ok(Self {
                environment,
                log_filter,
                http,
                telemetry,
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

    fn load(vars: &[(&str, &str)]) -> Result<AppConfig, ConfigError> {
        let vars: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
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
        ])
        .unwrap_err();

        let message = error.to_string();
        for key in [
            "BJJ_HTTP_BIND_ADDR",
            "BJJ_HTTP_REQUEST_TIMEOUT_SECS",
            "BJJ_HTTP_MAX_BODY_BYTES",
            "BJJ_CORS_ALLOWED_ORIGINS",
            "RUST_LOG",
        ] {
            assert!(message.contains(key), "{key} missing from {message}");
        }
        assert!(!message.contains("leak-"));
    }

    #[test]
    fn config_debug_output_does_not_contain_unrelated_environment() {
        let config = load(&[("BJJ_ENV", "dev-local"), ("BJJ_DATABASE_URL", "hunter2")]).unwrap();

        assert!(!format!("{config:?}").contains("hunter2"));
    }

    // AppConfig has no secret field yet. This stands in for one so the guarantee that a `Secret`
    // inside a config struct stays redacted is tested at the config level; the slice that adds
    // the first real secret (M1-05, `BJJ_DATABASE_URL`) must test `AppConfig` itself.
    #[test]
    fn secret_field_next_to_app_config_is_redacted_in_debug_output() {
        #[derive(Debug)]
        #[allow(dead_code)]
        struct ConfigWithSecret {
            app: AppConfig,
            database_url: Secret<String>,
        }
        let config = ConfigWithSecret {
            app: load(&[("BJJ_ENV", "dev-local")]).unwrap(),
            database_url: Secret::new("postgres://user:hunter2@host/db".to_owned()),
        };

        for output in [format!("{config:?}"), format!("{config:#?}")] {
            assert!(!output.contains("hunter2"), "{output}");
            assert!(output.contains("<redacted>"), "{output}");
        }
    }
}
