//! What each server runs on: its port, its log and when it is asked to stop.

use std::future::pending;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tracing_subscriber::EnvFilter;

/// Takes the port on this computer alone, or says why it can't be taken.
pub async fn listen(port: u16) -> Result<TcpListener, String> {
    TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|source| format!("can't listen on 127.0.0.1:{port}: {source}"))
}

/// Resolves on SIGTERM or Ctrl-C.
pub async fn stopped() {
    let interrupted = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::warn!(%error, "can't listen for Ctrl-C");
            pending::<()>().await;
        }
    };
    let terminated = async {
        match signal(SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::warn!(%error, "can't listen for SIGTERM");
                pending::<()>().await;
            }
        }
    };
    tokio::select! {
        () = interrupted => {},
        () = terminated => {},
    }
}

/// Starts the log of the program `name`, as its code is named: one line at the start and the errors. `RUST_LOG` says
/// otherwise.
pub fn start_log(name: &str) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(format!("warn,{name}=info")));
    // The service puts the time on each line it prints.
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .without_time()
        .with_ansi(false)
        .with_target(false)
        .init();
}
