//! HTTP server setup and lifecycle.

use anyhow::Context;
use axum::Router;
use tokio::net::TcpListener;
use tokio::signal;

use crate::config::Config;
use crate::error::ApiError;

/// The Depot API. No endpoint exists yet; every request gets a JSON 404.
///
/// Every endpoint added here is authenticated (see `docs/provider-api.md`).
pub fn router() -> Router {
    Router::new().fallback(not_found)
}

async fn not_found() -> ApiError {
    ApiError::NotFound
}

pub async fn serve(config: &Config) -> anyhow::Result<()> {
    let listener = TcpListener::bind(config.bind_addr)
        .await
        .with_context(|| format!("could not listen on {}", config.bind_addr))?;
    let local_addr = listener
        .local_addr()
        .context("could not read the listening address")?;
    tracing::info!(%local_addr, "Patina Depot listening");

    axum::serve(listener, router())
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("the Depot server stopped with an error")
}

/// Resolves on Ctrl+C, or on SIGTERM, which Docker sends on `docker stop`.
async fn shutdown_signal() {
    let interrupt = async {
        if let Err(error) = signal::ctrl_c().await {
            tracing::error!(%error, "could not listen for Ctrl+C");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match signal::unix::signal(signal::unix::SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(error) => {
                tracing::error!(%error, "could not listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = interrupt => {}
        () = terminate => {}
    }
    tracing::info!("shutting down");
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use patina_core::api::{ApiErrorBody, ApiErrorCode};
    use tower::ServiceExt;

    use super::*;

    const MAX_TEST_BODY_BYTES: usize = 64 * 1024;

    #[tokio::test]
    async fn unknown_paths_get_a_json_404() {
        let request = Request::get("/api/v1/does-not-exist")
            .body(Body::empty())
            .expect("request builds");

        let response = router().oneshot(request).await.expect("router responds");

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let bytes = to_bytes(response.into_body(), MAX_TEST_BODY_BYTES)
            .await
            .expect("body reads");
        let body: ApiErrorBody = serde_json::from_slice(&bytes).expect("body is an error body");
        assert_eq!(body.code, ApiErrorCode::NotFound);
    }
}
