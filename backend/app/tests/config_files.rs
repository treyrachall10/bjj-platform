#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers are not `#[test]` fns

//! Loads the committed per-environment files, dummy secrets, and the documented safety guards.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

use bjj_backend::config::AppConfig;

const LOCAL_DUMMY_URL: &str = "postgres://dummy:dummy-not-a-secret@127.0.0.1:5432/bjj";
const CLOUD_DUMMY_URL: &str =
    "postgres://dummy:dummy-not-a-secret@db.example.internal:5432/bjj?sslmode=require";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn parse_env_file(path: &Path) -> BTreeMap<String, String> {
    let text =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let mut vars = BTreeMap::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            panic!("{}:{}: expected KEY=VALUE", path.display(), index + 1);
        };
        vars.insert(key.trim().to_owned(), value.trim().to_owned());
    }
    vars
}

fn backend_file(name: &str) -> BTreeMap<String, String> {
    parse_env_file(&repo_root().join("config").join(format!("{name}.env")))
}

fn frontend_file(name: &str) -> BTreeMap<String, String> {
    parse_env_file(&repo_root().join("frontend/env").join(format!("{name}.env")))
}

/// Runs the documented local loader: already-exported variables win, and a file whose
/// `BJJ_ENV` disagrees with the selected environment or the process is refused.
fn load_environment(
    selected: &str,
    process: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, String> {
    let mut command = Command::new("bash");
    command.args([
        "-c",
        r#"
set -euo pipefail
root="$1"
selected="$2"
# shellcheck source=/dev/null
. "$root/config/load-backend-env.sh"
bjj_load_backend_env "$selected"
python3 -c 'import json, os, sys; json.dump(dict(os.environ), sys.stdout)'
"#,
        "bjj-load",
    ]);
    command.arg(repo_root());
    command.arg(selected);
    command.env_clear();
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    for (key, value) in process {
        command.env(key, value);
    }
    let output = command
        .output()
        .map_err(|error| format!("documented loader failed to start: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    serde_json_from_env(&output.stdout)
}

fn serde_json_from_env(bytes: &[u8]) -> Result<BTreeMap<String, String>, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("documented loader produced invalid env JSON: {error}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "documented loader env JSON was not an object".to_owned())?;
    let mut vars = BTreeMap::new();
    for (key, value) in object {
        let Some(text) = value.as_str() else {
            return Err(format!(
                "documented loader env value for {key} was not a string"
            ));
        };
        vars.insert(key.clone(), text.to_owned());
    }
    Ok(vars)
}

fn dummy_secrets(environment: &str) -> BTreeMap<String, String> {
    let mut secrets = BTreeMap::new();
    let url = if environment == "dev-local" {
        LOCAL_DUMMY_URL
    } else {
        CLOUD_DUMMY_URL
    };
    secrets.insert("BJJ_DATABASE_URL".to_owned(), url.to_owned());
    secrets
}

fn config_from(vars: &BTreeMap<String, String>) -> Result<AppConfig, String> {
    AppConfig::from_lookup(|key| vars.get(key).cloned()).map_err(|error| error.to_string())
}

fn source_without_tests(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap();
    text.split("#[cfg(test)]").next().unwrap().to_owned()
}

fn quoted_env_keys(source: &str) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let start = i + 1;
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            if i < bytes.len() {
                let candidate = &source[start..i];
                if is_env_key(candidate) {
                    keys.insert(candidate.to_owned());
                }
            }
        }
        i += 1;
    }
    keys
}

fn is_env_key(value: &str) -> bool {
    let mut chars = value.chars();
    let shaped = matches!(chars.next(), Some('A'..='Z'))
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && value.contains('_');
    if value == "PGHOST" || value == "PGHOSTADDR" || value == "RUST_LOG" {
        return true;
    }
    shaped
        && (value.starts_with("BJJ_")
            || value.starts_with("OTEL_")
            || value.starts_with("NEXT_PUBLIC_"))
}

fn catalog_keys(markdown: &str) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let mut rest = markdown;
    while let Some(start) = rest.find('`') {
        rest = &rest[start + 1..];
        let Some(end) = rest.find('`') else {
            break;
        };
        let name = rest[..end].trim();
        if is_env_key(name) {
            keys.insert(name.to_owned());
        }
        rest = &rest[end + 1..];
    }
    keys
}

fn compose_keys() -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for relative in ["compose/db.yaml", "compose/observability.yaml"] {
        let text = fs::read_to_string(repo_root().join(relative)).unwrap();
        let mut rest = text.as_str();
        while let Some(start) = rest.find("${") {
            rest = &rest[start + 2..];
            let end = rest
                .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
                .unwrap_or(rest.len());
            let name = &rest[..end];
            if is_env_key(name) {
                keys.insert(name.to_owned());
            }
            rest = &rest[end..];
        }
    }
    keys
}

fn documented_dev_password() -> String {
    ["bjj_dev", "password", "not_a_secret"].join("_")
}

#[test]
fn each_environment_file_plus_dummy_secrets_loads_and_validates() {
    for name in ["dev-local", "dev-cloud", "production"] {
        let file = backend_file(name);
        assert!(
            !file.contains_key("BJJ_DATABASE_URL"),
            "{name} must not commit the database URL"
        );
        assert!(
            !file.contains_key("OTEL_EXPORTER_OTLP_HEADERS"),
            "{name} must not commit exporter headers"
        );
        let merged = load_environment(name, &dummy_secrets(name)).unwrap();
        let config = config_from(&merged).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(config.environment.as_str(), name);
    }
}

#[test]
fn changing_only_the_environment_file_changes_sampling_and_log_defaults() {
    let local =
        config_from(&load_environment("dev-local", &dummy_secrets("dev-local")).unwrap()).unwrap();
    let cloud =
        config_from(&load_environment("dev-cloud", &dummy_secrets("dev-cloud")).unwrap()).unwrap();
    let production =
        config_from(&load_environment("production", &dummy_secrets("production")).unwrap())
            .unwrap();

    assert_eq!(local.telemetry.sampling_ratio, 1.0);
    assert_eq!(cloud.telemetry.sampling_ratio, 1.0);
    assert_eq!(production.telemetry.sampling_ratio, 0.2);
    assert!(local.log_filter.contains("debug"));
    assert_eq!(production.log_filter, "info");
    assert_ne!(
        local.http.bind_addr.to_string(),
        production.http.bind_addr.to_string()
    );
}

#[test]
fn process_environment_overrides_file_values() {
    let mut process = dummy_secrets("dev-local");
    process.insert("BJJ_HTTP_REQUEST_TIMEOUT_SECS".to_owned(), "5".to_owned());
    let merged = load_environment("dev-local", &process).unwrap();
    let config = config_from(&merged).unwrap();
    assert_eq!(config.http.request_timeout, Duration::from_secs(5));
}

#[test]
fn env_files_cannot_be_loaded_under_a_mismatched_environment() {
    let mut as_local = dummy_secrets("dev-local");
    as_local.insert("BJJ_ENV".to_owned(), "dev-local".to_owned());
    let error = load_environment("production", &as_local).unwrap_err();
    assert!(error.contains("cannot load"), "{error}");
    assert!(error.contains("BJJ_ENV"), "{error}");

    let error = load_environment("dev-cloud", &as_local).unwrap_err();
    assert!(error.contains("cannot load"), "{error}");

    let mut as_production = dummy_secrets("production");
    as_production.insert("BJJ_ENV".to_owned(), "production".to_owned());
    let error = load_environment("dev-local", &as_production).unwrap_err();
    assert!(error.contains("cannot load"), "{error}");
}

#[test]
fn documented_loader_refuses_a_file_whose_label_disagrees_with_the_selection() {
    let dir = std::env::temp_dir().join(format!("bjj-load-mismatch-{}", std::process::id()));
    fs::create_dir_all(dir.join("config")).unwrap();
    fs::write(
        dir.join("config/dev-local.env"),
        "BJJ_ENV=production\nBJJ_HTTP_REQUEST_TIMEOUT_SECS=30\n",
    )
    .unwrap();
    fs::copy(
        repo_root().join("config/load-backend-env.sh"),
        dir.join("config/load-backend-env.sh"),
    )
    .unwrap();

    let output = Command::new("bash")
        .args([
            "-c",
            r#"
set -euo pipefail
root="$1"
. "$root/config/load-backend-env.sh"
bjj_load_backend_env dev-local
"#,
            "bjj-load",
        ])
        .arg(&dir)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("BJJ_ENV disagrees with selected environment"),
        "{error}"
    );
}

#[test]
fn unsafe_combinations_fail_without_echoing_secrets() {
    let local = load_environment("dev-local", &dummy_secrets("dev-local")).unwrap();

    let mut remote_export = local.clone();
    remote_export.insert(
        "OTEL_EXPORTER_OTLP_ENDPOINT".to_owned(),
        "http://collector.production.example:4318".to_owned(),
    );
    let message = config_from(&remote_export).unwrap_err();
    assert!(message.contains("OTEL_EXPORTER_OTLP_ENDPOINT"), "{message}");
    assert!(
        !message.contains("collector.production.example"),
        "{message}"
    );

    remote_export.insert(
        "BJJ_TELEMETRY_ALLOW_NON_LOCAL_EXPORT".to_owned(),
        "true".to_owned(),
    );
    config_from(&remote_export).unwrap();

    let mut cloud = load_environment("production", &dummy_secrets("production")).unwrap();
    cloud.remove("OTEL_EXPORTER_OTLP_ENDPOINT");
    let message = config_from(&cloud).unwrap_err();
    assert!(
        message.contains("OTEL_EXPORTER_OTLP_ENDPOINT") || message.contains("OTEL_SDK_DISABLED"),
        "{message}"
    );

    cloud.insert("OTEL_SDK_DISABLED".to_owned(), "true".to_owned());
    config_from(&cloud).unwrap();

    cloud.insert(
        "OTEL_EXPORTER_OTLP_ENDPOINT".to_owned(),
        "http://collector.bjj-platform.example:4318".to_owned(),
    );
    let message = config_from(&cloud).unwrap_err();
    assert!(message.contains("OTEL_SDK_DISABLED"), "{message}");

    let mut weak_ssl = load_environment("production", &dummy_secrets("production")).unwrap();
    weak_ssl.insert(
        "BJJ_DATABASE_URL".to_owned(),
        "postgres://dummy:dummy-not-a-secret@db.example.internal:5432/bjj?sslmode=prefer"
            .to_owned(),
    );
    let message = config_from(&weak_ssl).unwrap_err();
    assert!(message.contains("sslmode=require"), "{message}");
    assert!(!message.contains("dummy-not-a-secret"), "{message}");

    let mut local_db = load_environment("dev-cloud", &dummy_secrets("dev-cloud")).unwrap();
    local_db.insert("BJJ_DATABASE_URL".to_owned(), LOCAL_DUMMY_URL.to_owned());
    let message = config_from(&local_db).unwrap_err();
    assert!(message.contains("BJJ_DATABASE_URL"), "{message}");
    assert!(!message.contains("127.0.0.1"), "{message}");

    for url in [
        "postgres://dummy:dummy-not-a-secret@db.example.internal:5432/bjj?sslmode=require&host=127.0.0.1",
        "postgres://dummy:dummy-not-a-secret@db.example.internal:5432/bjj?sslmode=require&hostaddr=127.0.0.1",
        "postgres://dummy:dummy-not-a-secret@db.example.internal:5432/bjj?sslmode=require&host=/var/run/postgresql",
        "postgres://dummy:dummy-not-a-secret@db.example.internal:5432/bjj?sslmode=require&sslmode=disable",
        "postgres://dummy:dummy-not-a-secret@db.example.internal:5432/bjj?sslmode=require&ssl-mode=disable",
        "postgres://dummy:dummy-not-a-secret@[::ffff:127.0.0.1]:5432/bjj?sslmode=require",
    ] {
        local_db.insert("BJJ_DATABASE_URL".to_owned(), url.to_owned());
        let message = config_from(&local_db).unwrap_err();
        assert!(message.contains("BJJ_DATABASE_URL"), "{url}: {message}");
        assert!(!message.contains("dummy-not-a-secret"), "{message}");
        assert!(!message.contains("127.0.0.1"), "{message}");
        assert!(!message.contains("/var/run/postgresql"), "{message}");
    }

    local_db.insert("BJJ_DATABASE_URL".to_owned(), CLOUD_DUMMY_URL.to_owned());
    local_db.insert("PGHOSTADDR".to_owned(), "127.0.0.1".to_owned());
    let message = config_from(&local_db).unwrap_err();
    assert!(message.contains("PGHOSTADDR"), "{message}");
    assert!(!message.contains("127.0.0.1"), "{message}");
    assert!(!message.contains("dummy-not-a-secret"), "{message}");

    local_db.insert(
        "BJJ_DATABASE_URL".to_owned(),
        "postgres://dummy:dummy-not-a-secret@db.example.internal:5432/bjj?sslmode=require&HOSTADDR=203.0.113.50"
            .to_owned(),
    );
    local_db.insert("PGHOSTADDR".to_owned(), "198.51.100.10".to_owned());
    let message = config_from(&local_db).unwrap_err();
    assert!(message.contains("PGHOSTADDR"), "{message}");
    assert!(!message.contains("dummy-not-a-secret"), "{message}");
    assert!(!message.contains("198.51.100.10"), "{message}");
    assert!(!message.contains("203.0.113.50"), "{message}");
}

#[test]
fn production_sampler_ratio_one_is_accepted() {
    let mut vars = load_environment("production", &dummy_secrets("production")).unwrap();
    vars.insert("OTEL_TRACES_SAMPLER_ARG".to_owned(), "1.0".to_owned());
    let config = config_from(&vars).unwrap();
    assert_eq!(config.telemetry.sampling_ratio, 1.0);
}

#[test]
fn frontend_environment_files_match_the_three_configs() {
    for name in ["dev-local", "dev-cloud", "production"] {
        let file = frontend_file(name);
        assert_eq!(
            file.get("NEXT_PUBLIC_APP_ENV").map(String::as_str),
            Some(name)
        );
        let api = file.get("NEXT_PUBLIC_API_BASE_URL").unwrap();
        if name == "dev-local" {
            assert!(api.starts_with("http://localhost"), "{api}");
        } else {
            assert!(api.starts_with("https://"), "{api}");
            assert!(!api.contains("localhost"), "{api}");
            assert!(!api.contains("127.0.0.1"), "{api}");
        }
    }
}

#[test]
fn cloud_files_do_not_contain_documented_dev_credentials() {
    let password = documented_dev_password();
    for relative in [
        "config/dev-cloud.env",
        "config/production.env",
        "frontend/env/dev-cloud.env",
        "frontend/env/production.env",
    ] {
        let text = fs::read_to_string(repo_root().join(relative)).unwrap();
        assert!(
            !text.contains(&password),
            "{relative} contains development-only credentials"
        );
    }
}

#[test]
fn variable_catalog_matches_variables_read_by_code() {
    let catalog =
        catalog_keys(&fs::read_to_string(repo_root().join("docs/CONFIGURATION.md")).unwrap());

    let mut backend = BTreeSet::new();
    for file in [
        "backend/app/src/config/mod.rs",
        "backend/app/src/config/http.rs",
        "backend/app/src/config/telemetry.rs",
        "backend/app/src/config/database.rs",
    ] {
        backend.extend(quoted_env_keys(&source_without_tests(
            &repo_root().join(file),
        )));
    }
    backend.insert("OTEL_EXPORTER_OTLP_HEADERS".to_owned());

    let frontend_src =
        fs::read_to_string(repo_root().join("frontend/src/shared/utils/env.ts")).unwrap();
    let mut frontend = BTreeSet::new();
    if frontend_src.contains("NEXT_PUBLIC_APP_ENV") {
        frontend.insert("NEXT_PUBLIC_APP_ENV".to_owned());
    }
    if frontend_src.contains("NEXT_PUBLIC_API_BASE_URL") {
        frontend.insert("NEXT_PUBLIC_API_BASE_URL".to_owned());
    }

    let compose = compose_keys();
    let sdk = BTreeSet::from([
        "OTEL_EXPORTER_OTLP_TIMEOUT".to_owned(),
        "OTEL_BSP_SCHEDULE_DELAY".to_owned(),
        "OTEL_BLRP_SCHEDULE_DELAY".to_owned(),
    ]);

    let mut expected = BTreeSet::new();
    expected.extend(backend.iter().cloned());
    expected.extend(frontend.iter().cloned());
    expected.extend(compose.iter().cloned());
    expected.extend(sdk.iter().cloned());

    for key in &expected {
        assert!(
            catalog.contains(key),
            "{key} is read by code or Compose but missing from docs/CONFIGURATION.md"
        );
    }
    for key in &catalog {
        assert!(
            expected.contains(key),
            "{key} is in docs/CONFIGURATION.md but is not read by backend config, frontend env, Compose, or the documented SDK timeout"
        );
    }
}

#[test]
fn gitignore_covers_secret_files_and_keeps_examples() {
    let gitignore = fs::read_to_string(repo_root().join(".gitignore")).unwrap();
    assert!(gitignore.lines().any(|line| line.trim() == ".env"));
    assert!(gitignore.lines().any(|line| line.trim() == "*.secrets.env"));
    assert!(gitignore.lines().any(|line| line.trim() == "!*.example"));
}

fn free_addr() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

fn wait_until_listening(addr: SocketAddr, child: &mut std::process::Child) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while TcpStream::connect(addr).is_err() {
        assert!(child.try_wait().unwrap().is_none(), "backend exited early");
        assert!(Instant::now() < deadline, "backend did not start listening");
        sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_same_binary_starts_with_each_environment_file() {
    for name in ["dev-local", "dev-cloud", "production"] {
        let merged = load_environment(name, &dummy_secrets(name)).unwrap();
        let addr = free_addr();
        let mut command = Command::new(env!("CARGO_BIN_EXE_bjj-backend"));
        command.env_clear();
        for (key, value) in &merged {
            command.env(key, value);
        }
        command.env("BJJ_HTTP_BIND_ADDR", addr.to_string());
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        wait_until_listening(addr, &mut child);

        let mut live = TcpStream::connect(addr).unwrap();
        live.write_all(
            b"GET /api/v1/health/live HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n",
        )
        .unwrap();
        let mut response = String::new();
        live.read_to_string(&mut response).unwrap();
        assert!(response.contains("200"), "{name}: {response}");
        assert!(response.contains(r#""status":"ok""#), "{name}: {response}");

        let _ = Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status();
        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                panic!("{name}: backend did not exit");
            }
            sleep(Duration::from_millis(50));
        };
        let mut logs = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut logs)
            .unwrap();
        assert!(status.success(), "{name}: {status:?}\n{logs}");
        assert!(logs.contains("starting backend"), "{name}: {logs}");
        assert!(!logs.contains("dummy-not-a-secret"), "{name}: {logs}");
        assert!(
            logs.contains("sampling_ratio") || logs.contains("sampling"),
            "{name}: {logs}"
        );
    }
}

#[test]
fn startup_log_includes_non_secret_settings() {
    let merged = load_environment("dev-local", &dummy_secrets("dev-local")).unwrap();
    let addr = free_addr();
    let mut command = Command::new(env!("CARGO_BIN_EXE_bjj-backend"));
    command.env_clear();
    for (key, value) in &merged {
        command.env(key, value);
    }
    command.env("BJJ_HTTP_BIND_ADDR", addr.to_string());
    command.stdout(Stdio::piped());
    let mut child = command.spawn().unwrap();
    wait_until_listening(addr, &mut child);
    let _ = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status();
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            child.kill().unwrap();
            panic!("backend did not exit");
        }
        sleep(Duration::from_millis(50));
    }
    let mut logs = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut logs)
        .unwrap();
    assert!(logs.contains("starting backend"), "{logs}");
    assert!(logs.contains("environment"), "{logs}");
    assert!(logs.contains("dev-local"), "{logs}");
    assert!(logs.contains("log_level"), "{logs}");
    assert!(logs.contains("debug"), "{logs}");
    assert!(logs.contains("sampling_ratio"), "{logs}");
    assert!(
        logs.contains("sampling_ratio=1.0")
            || logs.contains("sampling_ratio=1")
            || logs.contains(r#""sampling_ratio":1.0"#)
            || logs.contains(r#""sampling_ratio":1"#),
        "{logs}"
    );
    assert!(!logs.contains(LOCAL_DUMMY_URL), "{logs}");
    assert!(!logs.contains("dummy-not-a-secret"), "{logs}");
}
