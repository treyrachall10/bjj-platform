//! Telemetry settings: log format, trace sampling, OTLP export target and the export-isolation
//! guards that keep a local process from reporting into a shared or production backend.
//!
//! `OTEL_EXPORTER_OTLP_HEADERS` (credentials), `OTEL_EXPORTER_OTLP_TIMEOUT` and the batch
//! tunables (`OTEL_BSP_*`, `OTEL_BLRP_*`) are read by the OpenTelemetry SDK itself; they are
//! never copied into this configuration, so they cannot appear in its `Debug` output.

use std::{net::IpAddr, time::Duration};

use bjj_observability::{LogFormat, OtlpExport, TelemetryConfig};
use url::{Host, Url};

use super::{Environment, Reader};

const DEFAULT_SERVICE_NAME: &str = "bjj-backend";
const DEPLOYMENT_ENVIRONMENT_KEY: &str = "deployment.environment.name";

const SAMPLER_KEY: &str = "OTEL_TRACES_SAMPLER";
const SAMPLER_ARG_KEY: &str = "OTEL_TRACES_SAMPLER_ARG";
const ENDPOINT_KEY: &str = "OTEL_EXPORTER_OTLP_ENDPOINT";
const PROTOCOL_KEY: &str = "OTEL_EXPORTER_OTLP_PROTOCOL";
const DISABLED_KEY: &str = "OTEL_SDK_DISABLED";
const ALLOW_NON_LOCAL_KEY: &str = "BJJ_TELEMETRY_ALLOW_NON_LOCAL_EXPORT";
/// The collector service in `compose/observability.yaml`, resolvable from inside the Compose network.
const COMPOSE_COLLECTOR_HOST: &str = "otel-collector";

pub(super) fn load(
    reader: &mut Reader<'_>,
    environment: Environment,
    log_filter: &str,
) -> TelemetryConfig {
    let (service_name, resource_attributes) = load_resource(reader, environment);
    let service_version = resource_attributes
        .iter()
        .find(|(key, _)| key == "service.version")
        .map_or_else(
            || env!("CARGO_PKG_VERSION").to_owned(),
            |(_, version)| version.clone(),
        );

    TelemetryConfig {
        service_name,
        service_version,
        environment: environment.to_string(),
        resource_attributes: resource_attributes
            .into_iter()
            .filter(|(key, _)| key != "service.version")
            .collect(),
        log_format: match environment {
            Environment::DevLocal => LogFormat::Pretty,
            Environment::DevCloud | Environment::Production => LogFormat::Json,
        },
        log_filter: log_filter.to_owned(),
        sampling_ratio: load_sampling_ratio(reader, environment),
        otlp: load_export(reader, environment),
    }
}

/// `OTEL_SERVICE_NAME` and `OTEL_RESOURCE_ATTRIBUTES`. The name falls back to a
/// `service.name` attribute, then to the default. `deployment.environment.name` is always
/// `BJJ_ENV`, so a conflicting attribute is rejected rather than silently overridden.
fn load_resource(
    reader: &mut Reader<'_>,
    environment: Environment,
) -> (String, Vec<(String, String)>) {
    let mut attributes = Vec::new();
    if let Some(raw) = reader.get("OTEL_RESOURCE_ATTRIBUTES") {
        for entry in raw.split(',').map(str::trim).filter(|e| !e.is_empty()) {
            match entry.split_once('=') {
                Some((key, value)) if !key.trim().is_empty() => {
                    attributes.push((key.trim().to_owned(), value.trim().to_owned()));
                }
                _ => reader.fail(
                    "OTEL_RESOURCE_ATTRIBUTES",
                    "entries must be key=value pairs separated by commas",
                ),
            }
        }
    }

    if attributes
        .iter()
        .any(|(key, value)| key == DEPLOYMENT_ENVIRONMENT_KEY && value != environment.as_str())
    {
        reader.fail(
            "OTEL_RESOURCE_ATTRIBUTES",
            "deployment.environment.name must match BJJ_ENV or be omitted",
        );
    }
    attributes.retain(|(key, _)| key != DEPLOYMENT_ENVIRONMENT_KEY);

    let name_attribute = attributes
        .iter()
        .position(|(key, _)| key == "service.name")
        .map(|index| attributes.remove(index).1);
    let service_name = reader
        .get("OTEL_SERVICE_NAME")
        .or(name_attribute)
        .unwrap_or_else(|| DEFAULT_SERVICE_NAME.to_owned());
    (service_name, attributes)
}

/// Head sampling fraction: 1.0 in dev-local and dev-cloud, 0.2 in production, unless
/// `OTEL_TRACES_SAMPLER_ARG` says otherwise. Only the parent-based trace-id-ratio sampler
/// exists, so `OTEL_TRACES_SAMPLER` is validated rather than selecting anything.
fn load_sampling_ratio(reader: &mut Reader<'_>, environment: Environment) -> f64 {
    if reader
        .get(SAMPLER_KEY)
        .is_some_and(|sampler| sampler != "parentbased_traceidratio")
    {
        reader.fail(SAMPLER_KEY, "must be parentbased_traceidratio when set");
    }
    let default = match environment {
        Environment::Production => 0.2,
        Environment::DevLocal | Environment::DevCloud => 1.0,
    };
    let ratio = reader.parse_or(SAMPLER_ARG_KEY, "a number from 0.0 to 1.0", default);
    if (0.0..=1.0).contains(&ratio) {
        ratio
    } else {
        reader.fail(SAMPLER_ARG_KEY, "must be a number from 0.0 to 1.0");
        default
    }
}

/// Decides whether and where telemetry is exported, applying the isolation guards:
///
/// - dev-local may only export to loopback or a Compose-internal host, unless
///   `BJJ_TELEMETRY_ALLOW_NON_LOCAL_EXPORT=true`;
/// - dev-cloud and production need an endpoint, or `OTEL_SDK_DISABLED=true` as an explicit
///   acknowledgement that they run without telemetry;
/// - dev-local without an endpoint simply exports nothing.
fn load_export(reader: &mut Reader<'_>, environment: Environment) -> Option<OtlpExport> {
    if reader
        .get(PROTOCOL_KEY)
        .is_some_and(|protocol| protocol != "http/protobuf")
    {
        reader.fail(PROTOCOL_KEY, "must be http/protobuf when set");
    }

    let disabled = reader.parse_or(DISABLED_KEY, "true or false", false);
    let allow_non_local = reader.parse_or(ALLOW_NON_LOCAL_KEY, "true or false", false);
    let interval = Duration::from_millis(reader.positive_or(
        "OTEL_METRIC_EXPORT_INTERVAL",
        match environment {
            Environment::DevLocal => 15_000,
            Environment::DevCloud | Environment::Production => 60_000,
        },
    ));

    let raw_endpoint = reader.get(ENDPOINT_KEY);
    if disabled {
        if raw_endpoint.is_some() {
            reader.fail(
                DISABLED_KEY,
                &format!("true conflicts with {ENDPOINT_KEY}; unset one of them"),
            );
        }
        return None;
    }
    let Some(raw_endpoint) = raw_endpoint else {
        if environment != Environment::DevLocal {
            reader.fail(
                ENDPOINT_KEY,
                &format!("is required in {environment} unless {DISABLED_KEY}=true"),
            );
        }
        return None;
    };

    let Some((endpoint, host_is_local)) = parse_endpoint(&raw_endpoint) else {
        reader.fail(
            ENDPOINT_KEY,
            "must be an http URL without credentials, query or fragment (https endpoints are not supported yet)",
        );
        return None;
    };
    if environment == Environment::DevLocal && !host_is_local && !allow_non_local {
        reader.fail(
            ENDPOINT_KEY,
            &format!(
                "dev-local may only export to loopback or a Compose service host; set \
                 {ALLOW_NON_LOCAL_KEY}=true to export elsewhere deliberately"
            ),
        );
        return None;
    }
    Some(OtlpExport {
        endpoint,
        metric_export_interval: interval,
    })
}

/// Returns the endpoint without a trailing slash and whether its host is local: loopback,
/// `localhost`, or the `otel-collector` Compose service name.
///
/// Only `http` is accepted: the exporter is built without TLS support, so an `https` endpoint
/// would fail at runtime with only a warning. Other single-label names are not treated as local
/// because a DNS search domain could resolve them off the machine.
fn parse_endpoint(raw: &str) -> Option<(String, bool)> {
    let url = Url::parse(raw).ok()?;
    if url.scheme() != "http"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let local = match url.host()? {
        Host::Domain(domain) => domain == "localhost" || domain == COMPOSE_COLLECTOR_HOST,
        Host::Ipv4(ip) => IpAddr::V4(ip).is_loopback(),
        Host::Ipv6(ip) => IpAddr::V6(ip).is_loopback(),
    };
    Some((url.as_str().trim_end_matches('/').to_owned(), local))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use bjj_observability::LogFormat;

    use crate::config::{AppConfig, ConfigError};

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

    fn rejected(vars: &[(&str, &str)], key: &str) -> String {
        let message = load(vars).unwrap_err().to_string();
        assert!(message.contains(key), "{key} missing from {message}");
        message
    }

    const CLOUD_ENDPOINT: (&str, &str) = (
        "OTEL_EXPORTER_OTLP_ENDPOINT",
        "http://collector.internal.example:4318",
    );

    #[test]
    fn dev_local_defaults_to_pretty_logs_full_sampling_and_no_export() {
        let telemetry = load(&[("BJJ_ENV", "dev-local")]).unwrap().telemetry;

        assert_eq!(telemetry.log_format, LogFormat::Pretty);
        assert_eq!(telemetry.sampling_ratio, 1.0);
        assert!(telemetry.otlp.is_none());
        assert_eq!(telemetry.service_name, "bjj-backend");
        assert_eq!(telemetry.environment, "dev-local");
    }

    #[test]
    fn json_logs_and_per_environment_sampling_outside_dev_local() {
        for (environment, ratio) in [("dev-cloud", 1.0), ("production", 0.2)] {
            let telemetry = load(&[("BJJ_ENV", environment), CLOUD_ENDPOINT])
                .unwrap()
                .telemetry;

            assert_eq!(telemetry.log_format, LogFormat::Json, "{environment}");
            assert_eq!(telemetry.sampling_ratio, ratio, "{environment}");
            assert_eq!(telemetry.environment, environment);
        }
    }

    #[test]
    fn sampling_ratio_comes_from_the_sampler_argument() {
        for (arg, expected) in [("0", 0.0), ("0.0", 0.0), ("0.2", 0.2), ("1", 1.0)] {
            let telemetry = load(&[
                ("BJJ_ENV", "dev-local"),
                ("OTEL_TRACES_SAMPLER", "parentbased_traceidratio"),
                ("OTEL_TRACES_SAMPLER_ARG", arg),
            ])
            .unwrap()
            .telemetry;
            assert_eq!(telemetry.sampling_ratio, expected, "{arg}");
        }
    }

    #[test]
    fn invalid_sampler_settings_are_rejected_without_echoing_values() {
        for (key, value) in [
            ("OTEL_TRACES_SAMPLER_ARG", "1.5-leak"),
            ("OTEL_TRACES_SAMPLER_ARG", "-0.1"),
            ("OTEL_TRACES_SAMPLER_ARG", "NaN"),
            ("OTEL_TRACES_SAMPLER", "always_on-leak"),
        ] {
            let message = rejected(&[("BJJ_ENV", "dev-local"), (key, value)], key);
            assert!(!message.contains("leak"), "{message}");
        }
    }

    #[test]
    fn only_http_protobuf_is_supported() {
        let vars = |protocol| {
            [
                ("BJJ_ENV", "dev-local"),
                ("OTEL_EXPORTER_OTLP_PROTOCOL", protocol),
            ]
        };

        assert!(load(&vars("http/protobuf")).is_ok());
        rejected(&vars("grpc"), "OTEL_EXPORTER_OTLP_PROTOCOL");
    }

    #[test]
    fn dev_local_exports_to_loopback_and_the_compose_collector() {
        for endpoint in [
            "http://127.0.0.1:4318",
            "http://localhost:4318/",
            "http://[::1]:4318",
            "http://127.1.2.3:4318",
            "http://otel-collector:4318",
        ] {
            let telemetry = load(&[
                ("BJJ_ENV", "dev-local"),
                ("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint),
            ])
            .unwrap_or_else(|error| panic!("{endpoint}: {error}"))
            .telemetry;
            let export = telemetry.otlp.unwrap();
            assert!(!export.endpoint.ends_with('/'), "{}", export.endpoint);
        }
    }

    #[test]
    fn dev_local_refuses_non_local_export_without_the_override() {
        for endpoint in [
            "http://collector.example.com:4318",
            "http://collector:4318",
            "http://host.docker.internal:4318",
            "http://10.0.0.5:4318",
            "http://203.0.113.9:4318",
        ] {
            let vars = [
                ("BJJ_ENV", "dev-local"),
                ("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint),
            ];
            let message = rejected(&vars, "OTEL_EXPORTER_OTLP_ENDPOINT");
            assert!(!message.contains(endpoint), "{message}");

            let overridden = load(&[
                vars[0],
                vars[1],
                ("BJJ_TELEMETRY_ALLOW_NON_LOCAL_EXPORT", "true"),
            ])
            .unwrap();
            assert!(overridden.telemetry.otlp.is_some(), "{endpoint}");
        }
    }

    #[test]
    fn https_endpoints_are_rejected_in_every_environment_even_with_the_override() {
        for environment in ["dev-local", "dev-cloud", "production"] {
            let vars = [
                ("BJJ_ENV", environment),
                ("OTEL_EXPORTER_OTLP_ENDPOINT", "https://otlp.example.net"),
                ("BJJ_TELEMETRY_ALLOW_NON_LOCAL_EXPORT", "true"),
            ];
            let message = rejected(&vars, "OTEL_EXPORTER_OTLP_ENDPOINT");
            assert!(message.contains("https"), "{message}");
            assert!(!message.contains("otlp.example.net"), "{message}");
        }
    }

    #[test]
    fn cloud_environments_need_an_endpoint_or_an_explicit_disable() {
        for environment in ["dev-cloud", "production"] {
            rejected(&[("BJJ_ENV", environment)], "OTEL_EXPORTER_OTLP_ENDPOINT");

            let disabled =
                load(&[("BJJ_ENV", environment), ("OTEL_SDK_DISABLED", "true")]).unwrap();
            assert!(disabled.telemetry.otlp.is_none());

            let exporting = load(&[("BJJ_ENV", environment), CLOUD_ENDPOINT]).unwrap();
            assert_eq!(
                exporting.telemetry.otlp.unwrap().endpoint,
                "http://collector.internal.example:4318"
            );
        }
    }

    #[test]
    fn disabling_while_an_endpoint_is_set_is_a_conflict() {
        rejected(
            &[
                ("BJJ_ENV", "production"),
                CLOUD_ENDPOINT,
                ("OTEL_SDK_DISABLED", "true"),
            ],
            "OTEL_SDK_DISABLED",
        );
    }

    #[test]
    fn malformed_endpoints_are_rejected_without_echoing_them() {
        for endpoint in [
            "ftp://127.0.0.1",
            "127.0.0.1:4318",
            "http://user:pw-leak@127.0.0.1:4318",
            "http://127.0.0.1:4318/?token=leak",
            "http://127.0.0.1:4318/#leak",
            "not a url leak",
        ] {
            let message = rejected(
                &[
                    ("BJJ_ENV", "dev-local"),
                    ("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint),
                ],
                "OTEL_EXPORTER_OTLP_ENDPOINT",
            );
            assert!(!message.contains("leak"), "{message}");
        }
    }

    #[test]
    fn deployment_environment_always_matches_bjj_env() {
        let attributes = |value: &str| format!("deployment.environment.name={value},team=platform");

        let config = load(&[
            ("BJJ_ENV", "dev-local"),
            ("OTEL_RESOURCE_ATTRIBUTES", &attributes("dev-local")),
        ])
        .unwrap();
        assert_eq!(config.telemetry.environment, "dev-local");
        assert_eq!(
            config.telemetry.resource_attributes,
            [("team".to_owned(), "platform".to_owned())]
        );

        let message = rejected(
            &[
                ("BJJ_ENV", "dev-local"),
                ("OTEL_RESOURCE_ATTRIBUTES", &attributes("production")),
            ],
            "OTEL_RESOURCE_ATTRIBUTES",
        );
        assert!(!message.contains("production"), "{message}");
    }

    #[test]
    fn service_name_and_version_can_be_overridden() {
        let telemetry = load(&[
            ("BJJ_ENV", "dev-local"),
            ("OTEL_SERVICE_NAME", "custom"),
            (
                "OTEL_RESOURCE_ATTRIBUTES",
                "service.name=ignored,service.version=9.9.9",
            ),
        ])
        .unwrap()
        .telemetry;

        assert_eq!(telemetry.service_name, "custom");
        assert_eq!(telemetry.service_version, "9.9.9");
        assert!(telemetry.resource_attributes.is_empty());
    }

    #[test]
    fn malformed_resource_attributes_are_rejected() {
        rejected(
            &[
                ("BJJ_ENV", "dev-local"),
                ("OTEL_RESOURCE_ATTRIBUTES", "no-equals-leak"),
            ],
            "OTEL_RESOURCE_ATTRIBUTES",
        );
    }

    #[test]
    fn metric_export_interval_has_an_environment_default_and_an_override() {
        let interval = |vars: &[(&str, &str)]| {
            load(vars)
                .unwrap()
                .telemetry
                .otlp
                .unwrap()
                .metric_export_interval
                .as_millis()
        };
        let local = |extra: &[(&'static str, &'static str)]| {
            let mut vars = vec![
                ("BJJ_ENV", "dev-local"),
                ("OTEL_EXPORTER_OTLP_ENDPOINT", "http://127.0.0.1:4318"),
            ];
            vars.extend_from_slice(extra);
            vars
        };

        assert_eq!(interval(&local(&[])), 15_000);
        assert_eq!(
            interval(&local(&[("OTEL_METRIC_EXPORT_INTERVAL", "500")])),
            500
        );
        assert_eq!(
            interval(&[("BJJ_ENV", "production"), CLOUD_ENDPOINT]),
            60_000
        );
        rejected(
            &local(&[("OTEL_METRIC_EXPORT_INTERVAL", "0")]),
            "OTEL_METRIC_EXPORT_INTERVAL",
        );
    }

    #[test]
    fn export_headers_never_appear_in_config() {
        let config = load(&[
            ("BJJ_ENV", "production"),
            CLOUD_ENDPOINT,
            ("OTEL_EXPORTER_OTLP_HEADERS", "authorization=Basic hunter2"),
        ])
        .unwrap();

        assert!(!format!("{config:?}").contains("hunter2"));
    }
}
