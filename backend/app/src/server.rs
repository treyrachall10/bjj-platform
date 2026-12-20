//! Binding, serving and graceful shutdown.

use std::{future::Future, io, net::SocketAddr};

use axum::Router;
use tokio::net::TcpListener;
use tracing::{error, info};

use crate::{composition, config::AppConfig};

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

/// Runs the backend until SIGTERM or SIGINT, draining in-flight requests before returning.
pub async fn run(config: AppConfig) -> Result<(), RunError> {
    info!(
        version = env!("CARGO_PKG_VERSION"),
        environment = %config.environment,
        bind_addr = %config.http.bind_addr,
        "starting backend"
    );

    let router = composition::compose(&config);
    let addr = config.http.bind_addr;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|source| RunError::Bind { addr, source })?;
    if let Ok(local_addr) = listener.local_addr() {
        info!(%local_addr, "listening");
    }

    serve(listener, router, async {
        let signal = shutdown_signal().await;
        info!(
            signal,
            "shutdown signal received, draining in-flight requests"
        );
    })
    .await
    .map_err(RunError::Serve)?;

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
