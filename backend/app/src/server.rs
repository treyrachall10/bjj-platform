//! Binding, serving and graceful shutdown.

use std::{future::Future, io, net::SocketAddr};

use axum::Router;
use tokio::{net::TcpListener, sync::oneshot};
use tracing::{error, info, warn};

use crate::{
    composition,
    config::{AppConfig, Environment},
    http::errors,
};

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("failed to bind {addr}: {source}")]
    Bind {
        addr: SocketAddr,
        #[source]
        source: io::Error,
    },
    #[error("server error: {0}")]
    Serve(#[source] io::Error),
}

/// Runs the backend until SIGTERM or SIGINT, draining in-flight requests before returning. The
/// drain is bounded by the request timeout.
pub async fn run(config: AppConfig) -> Result<(), RunError> {
    info!(
        version = env!("CARGO_PKG_VERSION"),
        environment = %config.environment,
        bind_addr = %config.http.bind_addr,
        // First directive only: the rest of the default filter names crate targets
        // such as `opentelemetry_sdk`, which must not appear as raw SDK log lines.
        log_level = config.log_filter.split(',').next().unwrap_or("info"),
        sampling_ratio = config.telemetry.sampling_ratio,
        "starting backend"
    );
    if config.environment == Environment::Production
        && (config.telemetry.sampling_ratio - 1.0).abs() < f64::EPSILON
    {
        warn!(
            sampling_ratio = config.telemetry.sampling_ratio,
            "production sampler ratio is 1.0; the documented default is 0.2"
        );
    }

    errors::install_panic_hook();
    let drain_deadline = config.http.request_timeout;
    let router = composition::compose(&config);
    let addr = config.http.bind_addr;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|source| RunError::Bind { addr, source })?;
    if let Ok(local_addr) = listener.local_addr() {
        info!(%local_addr, "listening");
    }

    let (begin_drain, drain_requested) = oneshot::channel::<()>();
    let serving = serve(listener, router, async {
        let _ = drain_requested.await;
    });
    tokio::pin!(serving);

    let result = tokio::select! {
        result = &mut serving => result,
        signal = shutdown_signal() => {
            info!(
                signal,
                "shutdown signal received, draining in-flight requests"
            );
            let _ = begin_drain.send(());
            // Every request is bounded by the request timeout, so draining takes at most that
            // long; the deadline also covers connections that never become idle.
            match tokio::time::timeout(drain_deadline, &mut serving).await {
                Ok(result) => result,
                Err(_) => {
                    warn!(
                        deadline_secs = drain_deadline.as_secs(),
                        "drain deadline exceeded, dropping remaining connections"
                    );
                    Ok(())
                }
            }
        }
    };
    result.map_err(RunError::Serve)?;

    info!("shutdown complete");
    Ok(())
}

/// Serves `router` on `listener` until `shutdown` completes, then drains in-flight requests.
pub async fn serve(
    listener: TcpListener,
    router: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> io::Result<()> {
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown)
        .await
}

/// Resolves with the name of the first termination signal received.
async fn shutdown_signal() -> &'static str {
    let interrupt = async {
        match tokio::signal::ctrl_c().await {
            Ok(()) => "SIGINT",
            Err(source) => {
                error!(%source, "cannot listen for SIGINT");
                std::future::pending().await
            }
        }
    };

    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
                "SIGTERM"
            }
            Err(source) => {
                error!(%source, "cannot listen for SIGTERM");
                std::future::pending().await
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<&'static str>();

    tokio::select! {
        signal = interrupt => signal,
        signal = terminate => signal,
    }
}
