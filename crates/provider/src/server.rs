//! HTTP server setup and lifecycle.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use axum::Router;
use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::middleware::{self, Next};
use axum::response::{Redirect, Response};
use axum::routing::get;
use axum_server::tls_rustls::{RustlsAcceptor, RustlsConfig};
use patina_core::api::AccessMode;
use sqlx::SqlitePool;
use tokio::signal;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use crate::config::{self, Config, TlsSource};
use crate::error::ApiError;
use crate::logs::Logs;
use crate::proxies::{ProxyWatch, SeenProxies};
use crate::runtime::{ACCESS_MODE, Run, StartProblem, StartedWith};
use crate::settings::vault::Vault;
use crate::settings::{self, Environment, Resolved, Values, catalogue, store};
use crate::state::AppState;
use crate::{access, announce, db, library, routes, tls};

/// JSON bodies are small; uploads get their own limit on their own route.
const MAX_JSON_BODY_BYTES: usize = 64 * 1024;
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);
/// What background work gets to stop, for instance to finish a backup.
const WORK_GRACE: Duration = Duration::from_secs(20);
const BIND_ATTEMPTS: u32 = 40;
const BIND_RETRY: Duration = Duration::from_millis(250);
/// How long the owner has to use the admin page after changing the access
/// mode or the proxy.
pub const OWNER_PATIENCE: Duration = Duration::from_secs(10 * 60);
/// Between two attempts to undo those, when the database refuses one.
const UNDO_RETRY: Duration = Duration::from_secs(60);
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
        .merge(routes::metadata::client_router())
        .merge(routes::requests::client_router())
        .merge(routes::lan::router())
        .merge(routes::social::router())
        .merge(routes::feed::router())
        .merge(routes::modpacks::router())
        .merge(routes::emulator_data::router())
        .merge(routes::save_states::router())
        .merge(routes::scans::router())
        .merge(routes::prices::router())
        .merge(routes::sources::router())
        .merge(routes::remote::router())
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
                .merge(routes::metadata::admin_router())
                .merge(routes::requests::admin_router())
                .merge(routes::chat::admin_router())
                .merge(routes::challenges::admin_router())
                .merge(routes::discord::admin_router())
                .merge(routes::storage::router())
                .merge(routes::disks::router())
                .merge(routes::settings::router())
                .merge(routes::diagnostics::router())
                .merge(routes::setup::router()),
        )
        .layer(RequestBodyLimitLayer::new(MAX_JSON_BODY_BYTES));
    // Save, screenshot, shader cache and save state uploads stream to disk
    // under their own caps.
    let api = limited
        .merge(routes::saves::router())
        .merge(routes::screenshots::router())
        .merge(routes::social::upload_router())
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
        app = app
            .nest_service("/admin", pages)
            .route("/", get(|| async { Redirect::temporary("/admin/") }));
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

/// What a process serves with, through every restart.
pub struct Options {
    pub environment: Environment,
    pub logs: Arc<Logs>,
    /// Ends the process's last run.
    pub shutdown: CancellationToken,
    /// How long the owner has to come back after changing the access mode
    /// or the proxy.
    pub patience: Duration,
    /// Told about each run once it listens.
    pub started: Option<mpsc::UnboundedSender<AppState>>,
}

/// How a run ended.
enum Ended {
    Shutdown,
    Restart { undone: Vec<&'static str> },
}

/// Serves until `shutdown`, starting again in this process each time the
/// owner asks for a restart.
pub async fn run(options: Options) -> anyhow::Result<()> {
    let environment = &options.environment;
    let data_dir = match config::read_data_dir(|name| environment(name)) {
        Ok(data_dir) => data_dir,
        // Names everything that is missing, not the data folder alone.
        Err(error) => {
            let all = Config::from_lookup(|name| environment(name)).err();
            return Err(all.unwrap_or(error).into());
        }
    };
    std::fs::create_dir_all(&data_dir).context("could not create the data folder")?;
    // Held while serving, so a restore cannot replace the database under it.
    let _data_lock = crate::backup::lock_data_dir(&data_dir)?;
    let pool = db::open(&data_dir)
        .await
        .context("could not open the database")?;
    // Several crates enable rustls; name the provider so none is guessed.
    // An error means it is already named.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    let mut number = 1;
    let mut undone = Vec::new();
    let mut last_tls = None;
    let proxies = Arc::new(SeenProxies::default());
    loop {
        let started = start(
            &options,
            &pool,
            &data_dir,
            number,
            undone,
            &mut last_tls,
            proxies.clone(),
        )
        .await?;
        match serve(started, &options).await? {
            Ended::Shutdown => {
                pool.close().await;
                return Ok(());
            }
            Ended::Restart { undone: names } => {
                undone = names;
                number += 1;
                tracing::info!(number, "starting again with the saved settings");
            }
        }
    }
}

/// Ready to serve: everything that can fail has not.
struct Started {
    state: AppState,
    name: String,
    listener: std::net::TcpListener,
    tls: Option<RustlsConfig>,
    /// The settings that could shut the owner out, with the access mode to
    /// go back to.
    to_confirm: Option<(Vec<&'static str>, AccessMode)>,
    /// `None` when this start says nothing new about what works.
    to_remember: Option<ToRemember>,
}

/// What a later start may go back to, once the owner can reach this one.
struct ToRemember {
    access_mode: AccessMode,
    /// Settings this start did not use: what worked before stays.
    kept: Vec<&'static str>,
}

/// A set of values to start with.
struct Candidate {
    values: Values,
    access_mode: AccessMode,
    problem: Option<StartProblem>,
}

/// Starts with the saved settings, else the last ones that worked, else the
/// environment alone, so a wrong setting never leaves the owner without a
/// Depot to correct it in.
async fn start(
    options: &Options,
    pool: &SqlitePool,
    data_dir: &Path,
    number: u32,
    undone: Vec<&'static str>,
    last_tls: &mut Option<RustlsConfig>,
    proxies: Arc<SeenProxies>,
) -> anyhow::Result<Started> {
    let environment = &options.environment;
    let vault = {
        let data_dir = data_dir.to_owned();
        let key_file = environment(config::SETTINGS_KEY_FILE).ok();
        tokio::task::spawn_blocking(move || Vault::open(&data_dir, key_file.as_deref())).await?
    };
    let vault = Arc::new(vault);
    let settings = db::load_settings(pool).await?;
    let saved = store::load(pool, &vault, store::Stage::Saved).await?;
    let working_mode = store::working_access_mode(pool).await?;
    let working = store::load(pool, &vault, store::Stage::Working)
        .await?
        .values;
    let effective = settings::effective_values(&saved.values, environment);

    let mut candidates = vec![Candidate {
        values: saved.values.clone(),
        access_mode: settings.access_mode,
        problem: None,
    }];
    if let Some(access_mode) = working_mode
        && working != saved.values
    {
        candidates.push(Candidate {
            values: working.clone(),
            access_mode,
            problem: Some(StartProblem::PreviousSettings),
        });
    }
    if saved.values != Values::default() {
        candidates.push(Candidate {
            values: Values::default(),
            access_mode: working_mode.unwrap_or(settings.access_mode),
            problem: Some(StartProblem::EnvironmentOnly),
        });
    }

    let mut failure = None;
    for candidate in candidates {
        let is_saved = candidate.problem.is_none();
        let attempt = attempt(options, &candidate, data_dir, number, last_tls).await;
        let ready = match attempt {
            Ok(ready) => ready,
            Err(error) => {
                // Names variables and paths, never values.
                tracing::error!(
                    error = format!("{error:#}"),
                    "could not start with these settings"
                );
                failure = Some(error);
                continue;
            }
        };
        let left_out: Vec<&'static str> = ready
            .problems
            .iter()
            .filter_map(|problem| match problem {
                StartProblem::LeftOut(names) => Some(names.as_slice()),
                _ => None,
            })
            .flatten()
            .copied()
            .collect();
        // A start with other values than the saved ones teaches nothing, or
        // only what was known, once there is something to go back to.
        let to_remember = (is_saved || working_mode.is_none()).then(|| ToRemember {
            // Public mode without a certificate runs as LAN: that is not the
            // mode to go back to once the certificate is there again.
            access_mode: if ready.access_mode == candidate.access_mode {
                ready.access_mode
            } else {
                working_mode.unwrap_or(ready.access_mode)
            },
            kept: settings::with_their_features(
                left_out.into_iter().chain(saved.unreadable.iter().copied()),
            ),
        });
        let mut problems: Vec<_> = candidate
            .problem
            .into_iter()
            .chain(ready.problems)
            .collect();
        if !undone.is_empty() {
            problems.push(StartProblem::Undone(undone));
        }

        let mut risky = Vec::new();
        if is_saved && let Some(working_mode) = working_mode {
            let proxy = |values: &Values| {
                settings::effective_values(values, environment)
                    .get(catalogue::TRUSTED_PROXY)
                    .map(str::to_owned)
            };
            // Only what the owner changed and this run really uses: undoing
            // anything else would change nothing, and start the same again.
            let saved_proxy = proxy(&saved.values);
            if saved_proxy != proxy(&working) && saved_proxy == proxy(&ready.used) {
                risky.push(catalogue::TRUSTED_PROXY);
            }
            if settings.access_mode != working_mode && settings.access_mode == ready.access_mode {
                risky.push(ACCESS_MODE);
            }
        }
        let has_owner = sqlx::query_scalar!(r#"SELECT 1 AS "found!: i64" FROM owner"#)
            .fetch_optional(pool)
            .await?
            .is_some();
        let to_confirm = working_mode
            .filter(|_| has_owner && !risky.is_empty())
            .map(|mode| (risky, mode));

        let run = Run::new(
            number,
            environment.clone(),
            vault,
            options.logs.clone(),
            StartedWith {
                used: ready.used,
                effective,
                access_mode: settings.access_mode,
                problems,
            },
            proxies,
        );
        return Ok(Started {
            state: AppState::for_run(
                pool.clone(),
                ready.config,
                ready.access_mode,
                ready.fingerprint,
                run,
            ),
            name: settings.name,
            listener: ready.listener,
            tls: ready.tls,
            to_confirm,
            to_remember,
        });
    }
    Err(failure.unwrap_or_else(|| anyhow::anyhow!("there was nothing to start with")))
}

struct Ready {
    config: Config,
    used: Values,
    access_mode: AccessMode,
    fingerprint: Option<String>,
    tls: Option<RustlsConfig>,
    listener: std::net::TcpListener,
    problems: Vec<StartProblem>,
}

/// Does everything that can fail for one set of values.
async fn attempt(
    options: &Options,
    candidate: &Candidate,
    data_dir: &Path,
    number: u32,
    last_tls: &mut Option<RustlsConfig>,
) -> anyhow::Result<Ready> {
    let mut problems = Vec::new();
    let Resolved {
        mut config,
        used,
        left_out,
    } = {
        let values = candidate.values.clone();
        let environment = options.environment.clone();
        // Reads Docker secret files.
        tokio::task::spawn_blocking(move || {
            let resolved = settings::resolve(&values, &environment)?;
            Ok::<_, config::ConfigError>((settings::known_secrets(&values, &environment), resolved))
        })
        .await?
        .map(|(secrets, resolved)| {
            options.logs.hide(secrets);
            resolved
        })?
    };
    options.logs.set_filter(&config.log_filter);
    if !left_out.is_empty() {
        tracing::warn!(
            settings = left_out.join(", "),
            "saved settings that are not valid together are not used"
        );
        problems.push(StartProblem::LeftOut(left_out));
    }

    let mut access_mode = candidate.access_mode;
    if access_mode == AccessMode::Public && config.tls == TlsSource::SelfSigned {
        tracing::error!(
            "public mode needs a real certificate or a trusted proxy: serving the local network only"
        );
        access_mode = AccessMode::Lan;
        problems.push(StartProblem::PublicNeedsCertificate);
    }
    if let Some(import) = &config.import {
        let import = import.clone();
        let prepared =
            tokio::task::spawn_blocking(move || crate::imports::prepare(&import)).await?;
        if let Err(error) = prepared {
            tracing::error!(%error, "the import folder cannot be used: imports are off");
            config.import = None;
            config.acquisition = None;
            problems.push(StartProblem::ImportFolderUnusable);
        }
    }
    std::fs::create_dir_all(data_dir.join(library::DAT_DIR))
        .context("could not create the DAT folder")?;

    let (certificate, fingerprint) = match &config.tls {
        TlsSource::SelfSigned => {
            let data_dir = data_dir.to_owned();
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
    let tls = match certificate {
        None => None,
        Some((cert, key)) => match RustlsConfig::from_pem_file(cert, key).await {
            Ok(loaded) => {
                *last_tls = Some(loaded.clone());
                Some(loaded)
            }
            // A renewal gone wrong must not end a Depot that was running.
            Err(error) if last_tls.is_some() => {
                tracing::error!(%error, "could not load the TLS certificate: the previous one stays in use");
                last_tls.clone()
            }
            Err(error) => {
                return Err(error).context("could not load the TLS certificate");
            }
        },
    };
    let listener = bind(config.bind_addr, number > 1).await?;
    Ok(Ready {
        config,
        used,
        access_mode,
        fingerprint,
        tls,
        listener,
        problems,
    })
}

/// After a restart the system may take a moment to release the port.
async fn bind(address: SocketAddr, is_restart: bool) -> anyhow::Result<std::net::TcpListener> {
    let mut attempts = 0;
    loop {
        attempts += 1;
        match std::net::TcpListener::bind(address) {
            Ok(listener) => return Ok(listener),
            Err(error)
                if is_restart
                    && error.kind() == std::io::ErrorKind::AddrInUse
                    && attempts < BIND_ATTEMPTS =>
            {
                tokio::time::sleep(BIND_RETRY).await;
            }
            Err(error) => {
                return Err(error).with_context(|| format!("could not listen on {address}"));
            }
        }
    }
}

/// Background work for one run. All of it ends with the run.
fn spawn_workers(state: &AppState) {
    let run = &state.run;
    let scanning = state.clone();
    run.spawn(async move {
        let mut interval = tokio::time::interval(SCAN_INTERVAL);
        loop {
            interval.tick().await;
            library::scan(&scanning).await;
        }
    });
    run.spawn_until_done(crate::health::run_backup_schedule(state.clone()));
    run.spawn(crate::live::watch_alerts(state.clone()));
    run.spawn(crate::metadata::run(state.clone()));
    run.spawn(crate::title_list::run(state.clone()));
    run.spawn(crate::acquire::pipeline::run(state.clone()));
    // An import it started ends before a restart does.
    run.spawn_until_done(crate::intake::run(state.clone()));
    // A move it started ends, or is taken back at the next start.
    run.spawn_until_done(crate::disks::run(state.clone()));
    run.spawn(routes::social::sweep_stale_presence(state.clone()));
    run.spawn(routes::feed::watch_new_games(state.clone()));
    crate::discord_bot::start(state);
}

/// Remembers the settings this run started with, once it is sure the owner
/// can still reach it. Whatever else is wrong with this start, an access mode
/// and a proxy the owner confirmed are not asked about again.
async fn settle(
    state: AppState,
    to_confirm: Option<(Vec<&'static str>, AccessMode)>,
    to_remember: Option<ToRemember>,
    patience: Duration,
) {
    if let Some((names, working_mode)) = to_confirm
        && !state.run.did_owner_come(patience).await
    {
        tracing::error!(
            settings = names.join(", "),
            "the owner did not come back after these changed: undoing them"
        );
        let is_restart_needed = loop {
            match state
                .run
                .undo(&state.pool, names.clone(), working_mode)
                .await
            {
                Ok(is_needed) => break is_needed,
                Err(error) => {
                    tracing::error!(%error, "could not undo the settings: trying again");
                    tokio::time::sleep(UNDO_RETRY).await;
                }
            }
        };
        if is_restart_needed {
            state.run.ask_restart();
        }
        return;
    }
    let Some(to_remember) = to_remember else {
        return;
    };
    let marked = store::mark_working(
        &state.pool,
        &state.run.vault,
        &state.run.started_with.used,
        to_remember.access_mode,
        &to_remember.kept,
    )
    .await;
    if let Err(error) = marked {
        tracing::error!(%error, "could not remember the settings that work");
    }
}

async fn serve(started: Started, options: &Options) -> anyhow::Result<Ended> {
    let Started {
        state,
        name,
        listener,
        tls,
        to_confirm,
        to_remember,
    } = started;
    let address = listener
        .local_addr()
        .context("could not read the listening address")?;
    // Kept for the life of the run: dropping it stops the announcement.
    let _announcement = match &state.certificate_fingerprint {
        Some(fingerprint)
            if state.access_mode == AccessMode::Lan && announce::should_announce(address) =>
        {
            announce::start(&name, address, fingerprint)
                .map_err(|error| tracing::warn!(%error, "could not announce the Depot by mDNS"))
                .ok()
        }
        _ => None,
    };
    spawn_workers(&state);
    if to_confirm.is_some() {
        state.run.expect_owner(options.patience);
    }
    state.run.spawn(settle(
        state.clone(),
        to_confirm,
        to_remember,
        options.patience,
    ));

    let handle = axum_server::Handle::new();
    let supervisor = tokio::spawn({
        let handle = handle.clone();
        let state = state.clone();
        let shutdown = options.shutdown.clone();
        async move {
            // Before it listens, it would miss being told to stop.
            handle.listening().await;
            let is_restart = tokio::select! {
                () = shutdown.cancelled() => false,
                () = state.run.restart_asked() => true,
            };
            tracing::info!(is_restart, "stopping");
            // Live connections and background work first.
            state.run.end();
            handle.graceful_shutdown(Some(SHUTDOWN_GRACE));
            is_restart
        }
    });
    tracing::info!(
        %address,
        mode = ?state.access_mode,
        fingerprint = state.certificate_fingerprint.as_deref().unwrap_or("none"),
        number = state.run.number,
        "Patina Depot listening"
    );
    if let Some(started) = &options.started {
        // Only tests listen, and they may have stopped.
        let _ = started.send(state.clone());
    }
    let app = router(state.clone()).into_make_service_with_connect_info::<SocketAddr>();
    let served = match tls {
        Some(tls) => {
            axum_server::from_tcp(listener)
                .context("could not use the listening port")?
                .acceptor(ProxyWatch::new(
                    RustlsAcceptor::new(tls),
                    state.run.proxies.clone(),
                ))
                .handle(handle)
                .serve(app)
                .await
        }
        None => {
            axum_server::from_tcp(listener)
                .context("could not use the listening port")?
                .handle(handle)
                .serve(app)
                .await
        }
    };
    if let Err(error) = served {
        supervisor.abort();
        state.run.stop_work(WORK_GRACE).await;
        return Err(error).context("the Depot server stopped with an error");
    }
    let is_restart = supervisor.await?;
    state.run.stop_work(WORK_GRACE).await;
    Ok(if is_restart {
        Ended::Restart {
            undone: state.run.take_undone(),
        }
    } else {
        Ended::Shutdown
    })
}

/// Cancelled on Ctrl+C or SIGTERM.
pub fn shutdown_on_signal() -> CancellationToken {
    let shutdown = CancellationToken::new();
    let signalled = shutdown.clone();
    tokio::spawn(async move {
        shutdown_signal().await;
        signalled.cancel();
    });
    shutdown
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
}
