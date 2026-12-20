use std::process::ExitCode;

use bjj_backend::{config::AppConfig, server};

#[tokio::main]
async fn main() -> ExitCode {
    let config = match AppConfig::from_env() {
        Ok(config) => config,
        Err(error) => {
            bjj_observability::init_bootstrap_logging();
            tracing::error!(%error, "startup failed");
            return ExitCode::FAILURE;
        }
    };
    // Held until the process exits so queued telemetry is flushed after the server stops.
    let _telemetry = match bjj_observability::init(&config.telemetry) {
        Ok(telemetry) => telemetry,
        Err(error) => {
            bjj_observability::init_bootstrap_logging();
            tracing::error!(%error, "cannot start telemetry");
            return ExitCode::FAILURE;
        }
    };

    match server::run(config).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "backend stopped with an error");
            ExitCode::FAILURE
        }
    }
}
