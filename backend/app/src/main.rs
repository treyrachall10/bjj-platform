use std::process::ExitCode;

use bjj_backend::{config::AppConfig, logging, server};

#[tokio::main]
async fn main() -> ExitCode {
    let config = match AppConfig::from_env() {
        Ok(config) => config,
        Err(error) => {
            logging::init(logging::FALLBACK_FILTER);
            tracing::error!(%error, "startup failed");
            return ExitCode::FAILURE;
        }
    };
    logging::init(&config.log_filter);

    match server::run(config).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "backend stopped with an error");
            ExitCode::FAILURE
        }
    }
}
