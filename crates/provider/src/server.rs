//! HTTP server setup and lifecycle.

use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context, bail};
use axum::Router;
use axum::extract::Request;
use axum::handler::HandlerWithoutStateExt;
use axum::http::{HeaderValue, header};
use axum::middleware::{self, Next};
use axum::response::{Redirect, Response};
use axum::routing::get;
use patina_core::api::AccessMode;
use tokio::signal;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use crate::config::{Config, TlsSource};
use crate::error::ApiError;
use crate::state::AppState;
use crate::{access, announce, db, library, routes, tls};

/// JSON bodies are small; uploads get their own limit on their own route.
const MAX_JSON_BODY_BYTES: usize = 64 * 1024;
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);
/// Storage paths are scanned at startup and then this often.
const SCAN_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// Applies to the admin UI and the website. Their scripts and styles are files they ship.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; img-src 'self' data:; style-src 'self'; \
     script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

pub fn router(state: AppState) -> Router {
    // Every route reads at most a small JSON body, except uploads, which
    // stream to disk under the import size cap.
    let limited = Router::new()
        .merge(routes::client::router())
        .merge(routes::requests::client_router())
        .merge(routes::lan::router())
        .merge(routes::social::router())
        .merge(routes::feed::router())
        .merge(routes::modpacks::router())
        .merge(routes::emulator_data::router())
        .merge(routes::save_states::router())
        .merge(routes::scans::router())
        .merge(routes::prices::router())
        .merge(routes::remote::router())
        .merge(routes::groups::router())
        .merge(routes::group_events::router())
        .merge(routes::progress::router())
        .merge(routes::challenges::client_router())
        .merge(routes::public_profile::client_router())
        .merge(routes::recap::router())
        .merge(routes::compat::router())
        .merge(routes::performance::router())
        .merge(routes::progression::router())
        .merge(routes::controller_layouts::router())
        .merge(routes::chat::client_router())
        .merge(routes::invites::router())
        .merge(routes::discord::client_router())
        .nest(
            "/admin",
            routes::admin::router()
                .merge(routes::library::router())
                .merge(routes::requests::admin_router())
                .merge(routes::chat::admin_router())
                .merge(routes::challenges::admin_router())
                .merge(routes::discord::admin_router())
                .merge(routes::storage::router()),
        )
        .layer(RequestBodyLimitLayer::new(MAX_JSON_BODY_BYTES));
    // Save, screenshot, shader cache and save state uploads stream to disk
    // under their own caps.
    let api = limited
        .merge(routes::saves::router())
        .merge(routes::screenshots::router())
        .merge(routes::emulator_data::upload_router())
        .merge(routes::save_states::upload_router())
        .nest("/admin", routes::imports::router(MAX_JSON_BODY_BYTES))
        .fallback(not_found);

    let mut app = Router::new()
        .nest("/api/v1", api)
        .merge(routes::public_profile::page_router())
        .fallback(not_found);

    if let Some(admin_dir) = &state.config.admin_dir {
        let index = admin_dir.join("index.html");
        let pages = ServeDir::new(admin_dir).fallback(ServeFile::new(index));
        app = app.nest_service("/admin", pages);
    }
    if let Some(site_dir) = &state.config.site_dir {
        // Last in line: the API, the admin UI and profile pages match first.
        let site = ServeDir::new(site_dir)
            .call_fallback_on_method_not_allowed(true)
            .fallback(not_found.into_service());
        app = app.fallback_service(site);
    } else if state.config.admin_dir.is_some() {
        // Temporary: browsers keep a permanent redirect after a website is added.
        app = app.route("/", get(|| async { Redirect::temporary("/admin/") }));
    }

    app.layer(middleware::from_fn_with_state(
        state.clone(),
        access::enforce,
    ))
    .layer(middleware::from_fn(security_headers))
    .layer(TraceLayer::new_for_http())
    .with_state(state)
}

async fn not_found() -> ApiError {
    ApiError::NotFound
}

async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CONTENT_SECURITY_POLICY),
    );
    headers.insert(
        header::STRICT_TRANSPORT_SECURITY,
        HeaderValue::from_static("max-age=31536000"),
    );
    response
}

pub async fn serve(config: Config) -> anyhow::Result<()> {
    std::fs::create_dir_all(&config.data_dir).context("could not create the data folder")?;
    // Held while serving, so a restore cannot replace the database under it.
    let _data_lock = crate::backup::lock_data_dir(&config.data_dir)?;
    if let Some(import) = &config.import {
        crate::imports::prepare(&import.dir).context("could not create the import folders")?;
    }
    let pool = db::open(&config.data_dir)
        .await
        .context("could not open the database")?;
    let settings = db::load_settings(&pool).await?;
    let access_mode = settings.access_mode;

    let (certificate, fingerprint) = match &config.tls {
        TlsSource::SelfSigned if access_mode == AccessMode::Public => bail!(
            "public mode needs a real certificate: set PATINA_DEPOT_TLS_CERT_FILE and \
             PATINA_DEPOT_TLS_KEY_FILE, or PATINA_DEPOT_TRUSTED_PROXY for a reverse proxy"
        ),
        TlsSource::SelfSigned => {
            let data_dir = config.data_dir.clone();
            let generated =
                tokio::task::spawn_blocking(move || tls::ensure_self_signed(&data_dir)).await??;
            (
                Some((generated.cert, generated.key)),
                Some(generated.fingerprint),
            )
        }
        TlsSource::Files { cert, key } => (Some((cert.clone(), key.clone())), None),
        TlsSource::Proxy(_) => (None, None),
    };

    let bind_addr = config.bind_addr;
    // Kept for the life of the server: dropping it stops the announcement.
    let _announcement = match &fingerprint {
        Some(fingerprint)
            if access_mode == AccessMode::Lan && announce::should_announce(bind_addr) =>
        {
            announce::start(&settings.name, bind_addr, fingerprint)
                .map_err(|error| tracing::warn!(%error, "could not announce the Depot by mDNS"))
                .ok()
        }
        _ => None,
    };
    let state = AppState::new(pool, config, access_mode, fingerprint.clone());
    std::fs::create_dir_all(state.config.data_dir.join(library::DAT_DIR))
        .context("could not create the DAT folder")?;
    let scanning = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(SCAN_INTERVAL);
        loop {
            interval.tick().await;
            library::scan(&scanning).await;
        }
    });
    tokio::spawn(crate::health::run_backup_schedule(state.clone()));
    tokio::spawn(crate::live::watch_alerts(state.clone()));
    tokio::spawn(crate::acquire::pipeline::run(state.clone()));
    tokio::spawn(routes::social::sweep_stale_presence(state.clone()));
    tokio::spawn(routes::feed::watch_new_games(state.clone()));
    tokio::spawn(routes::group_events::send_reminders(state.clone()));
    crate::discord_bot::start(&state);
    let app = router(state).into_make_service_with_connect_info::<SocketAddr>();

    let handle = axum_server::Handle::new();
    let shutdown_handle = handle.clone();
    tokio::spawn(async move {
        shutdown_signal().await;
        shutdown_handle.graceful_shutdown(Some(SHUTDOWN_GRACE));
    });

    tracing::info!(
        address = %bind_addr,
        mode = ?access_mode,
        fingerprint = fingerprint.as_deref().unwrap_or("none"),
        "Patina Depot listening"
    );
    match certificate {
        Some((cert, key)) => {
            // Several crates enable rustls; name the provider so none is guessed.
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            let tls_config = axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key)
                .await
                .context("could not load the TLS certificate")?;
            axum_server::bind_rustls(bind_addr, tls_config)
                .handle(handle)
                .serve(app)
                .await
        }
        None => axum_server::bind(bind_addr).handle(handle).serve(app).await,
    }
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
