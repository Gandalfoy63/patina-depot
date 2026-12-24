//! The Diagnostics page: looks at everything the Depot depends on and says
//! what is wrong and how to fix it. Findings are kept without a language,
//! then put into the reader's. None holds a secret; the text version leaves
//! out people's names and the public address too.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::join_all;
use patina_core::api::AccessMode;
use patina_core::depot_settings::{
    CheckArea, CheckDetail, CheckState, DiagnosticCheck, DiagnosticsReport, SettingService,
    TestOutcome,
};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct};
use sqlx::SqlitePool;

use crate::access;
use crate::acquire::search::parse_date;
use crate::config;
use crate::db::now_seconds;
use crate::i18n::{Argument, Locale, has_message, translate};
use crate::logs::Logs;
use crate::redact;
use crate::runtime::{ACCESS_MODE, StartProblem};
use crate::service_tests::{self, Tested};
use crate::settings::catalogue::{self, CATALOGUE};
use crate::settings::store::{self, Stage};
use crate::settings::{self, merged, view};
use crate::state::AppState;

const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
/// Answers at once, with a `Date`, and is up whenever Steam is.
const CLOCK_URL: &str = "https://api.steampowered.com/";
const CLOCK_WARNING_SECONDS: i64 = 60;
const CLOCK_PROBLEM_SECONDS: i64 = 300;
const SECONDS_PER_HOUR: i64 = 60 * 60;
/// A backup may run a little late, or wait for a Depot that was off.
const BACKUP_MARGIN_SECONDS: i64 = 2 * SECONDS_PER_HOUR;
const BYTES_PER_GB: i64 = 1_000_000_000;
const REPORT_LOG_LINES: usize = 20;
const CHECK_KEY: &str = "diagnostics_checked_at";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    Text(String),
    Number(i64),
    /// Settings, by name.
    Settings(Vec<&'static str>),
    /// A message of its own.
    Message(&'static str),
}

/// One check's result, in no language yet.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Finding {
    id: String,
    area: CheckArea,
    state: CheckState,
    /// The messages are `check-{code}` and `check-{code}-fix`.
    code: String,
    /// What the title is about, when the area has several.
    subject: Option<String>,
    arguments: Vec<(&'static str, Value)>,
    /// Another message than the code's own.
    fix: Option<&'static str>,
    details: Vec<(&'static str, String)>,
}

impl Finding {
    fn new(area: CheckArea, state: CheckState, code: impl Into<String>) -> Self {
        Self {
            id: area_id(area).to_owned(),
            area,
            state,
            code: code.into(),
            subject: None,
            arguments: Vec::new(),
            fix: None,
            details: Vec::new(),
        }
    }

    fn about(mut self, id: impl std::fmt::Display, subject: impl Into<String>) -> Self {
        self.id = format!("{}_{id}", self.id);
        self.subject = Some(subject.into());
        self
    }

    fn with(mut self, name: &'static str, value: Value) -> Self {
        self.arguments.push((name, value));
        self
    }

    fn detail(mut self, label: &'static str, value: impl std::fmt::Display) -> Self {
        self.details.push((label, value.to_string()));
        self
    }
}

pub struct Findings {
    checked_at: i64,
    findings: Vec<Finding>,
}

const fn area_id(area: CheckArea) -> &'static str {
    match area {
        CheckArea::Start => "start",
        CheckArea::Version => "version",
        CheckArea::Database => "database",
        CheckArea::DataFolder => "data_folder",
        CheckArea::Storage => "storage",
        CheckArea::Import => "import",
        CheckArea::Backup => "backup",
        CheckArea::DiskSpace => "disk_space",
        CheckArea::PublicAddress => "public_address",
        CheckArea::AccessMode => "access_mode",
        CheckArea::Clock => "clock",
        CheckArea::Secrets => "secrets",
        CheckArea::Environment => "environment",
        CheckArea::Service => "service",
        CheckArea::DiscordBot => "discord_bot",
        CheckArea::WakeOnLan => "wake_on_lan",
    }
}

/// Runs every check. Those that ask the network run together.
pub async fn run(state: &AppState) -> Result<Findings, sqlx::Error> {
    let mut findings = start(state);
    findings.push(
        Finding::new(CheckArea::Version, CheckState::Ok, "version_ok")
            .with("version", Value::Text(env!("CARGO_PKG_VERSION").to_owned()))
            .detail(
                "system",
                format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            ),
    );
    findings.push(database(&state.pool).await);
    findings.extend(storage(state).await?);
    findings.extend(folders(state).await);
    findings.extend(saved_settings(state).await?);
    findings.extend(access_mode(state).await?);

    let (public_address, clock, services) =
        tokio::join!(public_address(state), clock(state), services(state));
    findings.push(public_address);
    findings.push(clock);
    findings.extend(services);
    if state.config.discord_bot_token.is_some() {
        let is_connected = state
            .discord_bot_connected
            .load(std::sync::atomic::Ordering::Relaxed);
        findings.push(if is_connected {
            Finding::new(CheckArea::DiscordBot, CheckState::Ok, "discord_bot_ok")
        } else {
            Finding::new(
                CheckArea::DiscordBot,
                CheckState::Warning,
                "discord_bot_offline",
            )
        });
    }
    if state.config.wake_on_lan.is_some() {
        findings.push(wake_on_lan().await);
    }
    Ok(Findings {
        checked_at: now_seconds(),
        findings,
    })
}

fn start(state: &AppState) -> Vec<Finding> {
    let problems = &state.run.started_with.problems;
    if problems.is_empty() {
        return vec![Finding::new(CheckArea::Start, CheckState::Ok, "start_ok")];
    }
    problems
        .iter()
        .enumerate()
        .map(|(index, problem)| {
            let (check_state, code) = match problem {
                StartProblem::LeftOut(_) => (CheckState::Problem, "start_left_out"),
                StartProblem::PreviousSettings => (CheckState::Problem, "start_previous"),
                StartProblem::EnvironmentOnly => (CheckState::Problem, "start_environment"),
                StartProblem::ImportFolderUnusable => (CheckState::Problem, "start_import"),
                StartProblem::PublicNeedsCertificate => (CheckState::Problem, "start_public"),
                StartProblem::Undone(_) => (CheckState::Warning, "start_undone"),
            };
            let mut finding = Finding::new(CheckArea::Start, check_state, code);
            finding.id = format!("start_{index}");
            match problem {
                StartProblem::LeftOut(names) | StartProblem::Undone(names) => {
                    let minutes = crate::server::OWNER_PATIENCE.as_secs() / 60;
                    finding.with("names", Value::Settings(names.clone())).with(
                        "minutes",
                        Value::Number(i64::try_from(minutes).unwrap_or_default()),
                    )
                }
                _ => finding,
            }
        })
        .collect()
}

async fn database(pool: &SqlitePool) -> Finding {
    let now = now_seconds().to_string();
    let result: Result<bool, sqlx::Error> = async {
        sqlx::query!(
            "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            CHECK_KEY,
            now
        )
        .execute(pool)
        .await?;
        let read = sqlx::query_scalar!("SELECT value FROM settings WHERE key = ?", CHECK_KEY)
            .fetch_one(pool)
            .await?;
        Ok(read == now)
    }
    .await;
    if let Err(error) = &result {
        tracing::warn!(%error, "the database check failed");
    }
    if result.unwrap_or(false) {
        Finding::new(CheckArea::Database, CheckState::Ok, "database_ok")
    } else {
        Finding::new(CheckArea::Database, CheckState::Problem, "database_failed")
    }
}

/// Blocking: writes a small file and removes it.
pub fn can_write(folder: &Path) -> bool {
    use std::io::Write;

    let path = folder.join(format!(".patina-check-{}", uuid::Uuid::new_v4()));
    let written = std::fs::File::create_new(&path).and_then(|mut file| file.write_all(b"patina"));
    let is_created = written.is_ok() || path.exists();
    let removed = if is_created {
        std::fs::remove_file(&path)
    } else {
        Ok(())
    };
    let result = written.and(removed);
    if let Err(error) = &result {
        tracing::warn!(%error, folder = %folder.display(), "a folder failed its write check");
    }
    result.is_ok()
}

async fn storage(state: &AppState) -> Result<Vec<Finding>, sqlx::Error> {
    let paths = state.config.storage_paths.clone();
    if paths.is_empty() {
        let mut finding = Finding::new(CheckArea::Storage, CheckState::Warning, "storage_none");
        finding.id = "storage_none".to_owned();
        return Ok(vec![finding]);
    }
    let import_library = state
        .config
        .import
        .as_ref()
        .map(|import| import.released.clone());
    let read = tokio::task::spawn_blocking(move || {
        paths
            .into_iter()
            .map(|path| {
                let code = if !path.is_dir() {
                    Some("storage_missing")
                } else if std::fs::read_dir(&path).is_err() {
                    Some("storage_unreadable")
                } else {
                    None
                };
                (path, code)
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_else(|error| {
        tracing::error!(%error, "the storage check thread failed");
        Vec::new()
    });
    let mut findings = Vec::new();
    for (index, (path, failure)) in read.into_iter().enumerate() {
        let text = path.display().to_string();
        let games = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!: i64" FROM games
               WHERE storage_path = ? AND is_missing = 0 AND kind = 'game'"#,
            text
        )
        .fetch_one(&state.pool)
        .await?;
        // The import folder's own library fills up by itself.
        let may_be_empty = import_library.as_ref() == Some(&path);
        let (check_state, code) = match failure {
            Some(code) => (CheckState::Problem, code),
            None if games == 0 && !may_be_empty => (CheckState::Warning, "storage_empty"),
            None => (CheckState::Ok, "storage_ok"),
        };
        findings.push(
            Finding::new(CheckArea::Storage, check_state, code)
                .about(index + 1, text)
                .with("count", Value::Number(games))
                .detail("games", games),
        );
    }
    Ok(findings)
}

/// The data, import and backup folders, and the disks under all of them.
async fn folders(state: &AppState) -> Vec<Finding> {
    let config = &state.config;
    let data_dir = config.data_dir.clone();
    let import_dir = config.import.as_ref().map(|import| import.dir.clone());
    let backup = config.backup.clone();
    let mut disks: Vec<PathBuf> = vec![data_dir.clone()];
    disks.extend(config.storage_paths.iter().cloned());
    disks.extend(backup.iter().map(|backup| backup.dir.clone()));
    let checked = tokio::task::spawn_blocking(move || {
        let data = can_write(&data_dir);
        let import = import_dir.map(|dir| {
            let is_ok = can_write(&dir) && can_write(&dir.join(crate::imports::INBOX_DIR));
            (dir, is_ok)
        });
        // A folder a first backup would make is as good as one that exists.
        let backup = backup.map(|backup| {
            let is_ok = std::fs::create_dir_all(&backup.dir).is_ok() && can_write(&backup.dir);
            (backup, is_ok)
        });
        (
            data,
            import,
            backup,
            crate::health::disk_health(&disks),
            data_dir,
        )
    })
    .await;
    let (data, import, backup, disks, data_dir) = match checked {
        Ok(checked) => checked,
        Err(error) => {
            tracing::error!(%error, "the folder check thread failed");
            return Vec::new();
        }
    };

    let mut findings = vec![
        if data {
            Finding::new(CheckArea::DataFolder, CheckState::Ok, "data_folder_ok")
        } else {
            Finding::new(
                CheckArea::DataFolder,
                CheckState::Problem,
                "data_folder_failed",
            )
        }
        .detail("path", data_dir.display()),
    ];
    if let Some((dir, is_ok)) = import {
        findings.push(
            if is_ok {
                Finding::new(CheckArea::Import, CheckState::Ok, "import_ok")
            } else {
                Finding::new(CheckArea::Import, CheckState::Problem, "import_failed")
            }
            .detail("path", dir.display()),
        );
    }
    findings.extend(shares(state).await);
    findings.push(match backup {
        None => Finding::new(CheckArea::Backup, CheckState::Warning, "backup_off"),
        Some((backup, is_ok)) => {
            let latest = crate::health::last_backup_at(&backup.dir).await;
            let age = latest.map(|latest| (now_seconds() - latest).max(0));
            let interval = i64::from(backup.interval_hours) * SECONDS_PER_HOUR;
            let (check_state, code) = match age {
                _ if !is_ok => (CheckState::Problem, "backup_failed"),
                None => (CheckState::Warning, "backup_none"),
                Some(age) if age > interval + BACKUP_MARGIN_SECONDS => {
                    (CheckState::Problem, "backup_old")
                }
                Some(_) => (CheckState::Ok, "backup_ok"),
            };
            Finding::new(CheckArea::Backup, check_state, code)
                .with(
                    "hours",
                    Value::Number(age.unwrap_or_default() / SECONDS_PER_HOUR),
                )
                .detail("path", backup.dir.display())
                .detail("interval", backup.interval_hours)
        }
    });

    // One finding per disk: several folders often share one.
    let mut seen = Vec::new();
    for disk in disks {
        let (Some(free), Some(total)) = (disk.free_bytes, disk.total_bytes) else {
            continue;
        };
        if seen.contains(&(free, total)) {
            continue;
        }
        seen.push((free, total));
        let is_low = crate::health::is_disk_low(&disk);
        findings.push(
            Finding::new(
                CheckArea::DiskSpace,
                if is_low {
                    CheckState::Warning
                } else {
                    CheckState::Ok
                },
                if is_low { "disk_low" } else { "disk_ok" },
            )
            .about(seen.len(), disk.path)
            .with("free", Value::Number(free / BYTES_PER_GB))
            .with("total", Value::Number(total / BYTES_PER_GB)),
        );
    }
    findings
}

/// The shares tree and every import disk. A share that is asleep or gone is
/// not waited for.
async fn shares(state: &AppState) -> Vec<Finding> {
    let Some(tree) = state.config.shares_dir.clone() else {
        return Vec::new();
    };
    let is_there = crate::disks::list_folder(state, String::new()).await;
    let is_there = matches!(is_there, Ok(Ok(_)));
    let mut findings = vec![
        if is_there {
            Finding::new(CheckArea::Import, CheckState::Ok, "shares_ok")
        } else {
            Finding::new(CheckArea::Import, CheckState::Problem, "shares_failed")
        }
        .about("shares", tree.display().to_string())
        .detail("path", tree.display()),
    ];
    let disks = match crate::disks::store::disks(&state.pool).await {
        Ok(disks) => disks,
        Err(error) => {
            tracing::error!(%error, "could not read the import disks");
            return findings;
        }
    };
    for (index, disk) in disks.iter().enumerate() {
        let (check_state, code) = match crate::disks::look_at(state, disk).await {
            Ok((_, true)) => (CheckState::Ok, "import_disk_ok"),
            Ok((_, false)) if disk.mode == patina_core::api::DiskMode::Copy => {
                (CheckState::Ok, "import_disk_ok")
            }
            Ok((_, false)) => (CheckState::Warning, "import_disk_read_only"),
            Err(_) => (CheckState::Warning, "import_disk_away"),
        };
        findings.push(
            Finding::new(CheckArea::Import, check_state, code)
                .about(format!("disk_{}", index + 1), &disk.name)
                .detail("path", &disk.path),
        );
    }
    findings
}

/// Secrets that no longer open, and settings that are in both places.
async fn saved_settings(state: &AppState) -> Result<Vec<Finding>, sqlx::Error> {
    let saved = store::load(&state.pool, &state.run.vault, Stage::Saved).await?;
    let secrets = if !state.run.vault.has_key() {
        Finding::new(CheckArea::Secrets, CheckState::Problem, "secrets_no_key")
    } else if saved.unreadable.is_empty() {
        Finding::new(CheckArea::Secrets, CheckState::Ok, "secrets_ok")
    } else {
        Finding::new(
            CheckArea::Secrets,
            CheckState::Problem,
            "secrets_unreadable",
        )
        .with(
            "names",
            Value::Settings(saved.unreadable.iter().copied().collect()),
        )
    };
    let environment = &state.run.environment;
    let from_environment = settings::effective_values(&settings::Values::default(), environment);
    let both: Vec<&'static str> = CATALOGUE
        .iter()
        .map(|definition| definition.name)
        .filter(|name| saved.values.has(name) && from_environment.has(name))
        .collect();
    let overridden = if both.is_empty() {
        Finding::new(CheckArea::Environment, CheckState::Ok, "environment_ok")
    } else {
        Finding::new(
            CheckArea::Environment,
            CheckState::Ok,
            "environment_overridden",
        )
        .with("names", Value::Settings(both))
    };
    Ok(vec![secrets, overridden])
}

const fn mode_message(mode: AccessMode) -> &'static str {
    match mode {
        AccessMode::Lan => "access-lan",
        AccessMode::Tailscale => "access-tailscale",
        AccessMode::Public => "access-public",
    }
}

async fn access_mode(state: &AppState) -> Result<Option<Finding>, sqlx::Error> {
    let saved = crate::db::load_settings(&state.pool).await?.access_mode;
    let is_outside = public_host(state)
        .and_then(|host| host.parse::<std::net::IpAddr>().ok())
        .is_some_and(|address| !access::is_allowed(state.access_mode, address));
    let (check_state, code) = if saved != state.run.started_with.access_mode {
        (CheckState::Warning, "access_mode_waiting")
    } else if is_outside {
        (CheckState::Warning, "access_mode_address")
    } else {
        (CheckState::Ok, "access_mode_ok")
    };
    Ok(Some(
        Finding::new(CheckArea::AccessMode, check_state, code)
            .with("mode", Value::Message(mode_message(state.access_mode))),
    ))
}

/// The host in the public address, without brackets.
fn public_host(state: &AppState) -> Option<String> {
    let url = reqwest::Url::parse(state.config.public_url.as_deref()?).ok()?;
    url.host_str()
        .map(|host| host.trim_matches(['[', ']']).to_owned())
}

pub fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

/// Accepts any certificate and remembers it: the check compares it with the
/// Depot's own, and sends nothing but a request for a public page.
#[derive(Debug)]
struct Recorder {
    provider: Arc<CryptoProvider>,
    fingerprint: Arc<Mutex<Option<String>>>,
}

impl ServerCertVerifier for Recorder {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        *self.fingerprint.lock().expect("never poisoned") =
            Some(crate::tls::fingerprint(end_entity.as_ref()));
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn http() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .user_agent("Patina")
        .timeout(HTTP_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        // Straight there, as launchers go.
        .no_proxy()
}

async fn public_address(state: &AppState) -> Finding {
    let warning = |code| Finding::new(CheckArea::PublicAddress, CheckState::Warning, code);
    let (Some(url), Some(host)) = (state.config.public_url.as_deref(), public_host(state)) else {
        return warning("public_address_none");
    };
    if is_loopback(&host) {
        return warning("public_address_loopback");
    }
    let outcome = match &state.certificate_fingerprint {
        Some(own) => self_signed_answer(url, own).await,
        None => trusted_answer(url).await,
    };
    match outcome {
        Ok(()) => Finding::new(
            CheckArea::PublicAddress,
            CheckState::Ok,
            "public_address_ok",
        ),
        // Many routers do not let a machine reach itself from outside.
        Err("public_address_no_answer") => warning("public_address_no_answer"),
        Err(code) => Finding::new(CheckArea::PublicAddress, CheckState::Problem, code),
    }
}

/// Launchers pin the Depot's own certificate: it must be the one there.
async fn self_signed_answer(url: &str, own: &str) -> Result<(), &'static str> {
    const NO_ANSWER: &str = "public_address_no_answer";
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let seen = Arc::new(Mutex::new(None));
    let tls = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|_| NO_ANSWER)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Recorder {
            provider,
            fingerprint: seen.clone(),
        }))
        .with_no_client_auth();
    let client = http()
        .tls_backend_preconfigured(tls)
        .build()
        .map_err(|_| NO_ANSWER)?;
    // Only the certificate matters, not the answer.
    let answered = client.get(url).send().await;
    let seen = seen.lock().expect("never poisoned").take();
    match seen {
        Some(fingerprint) if fingerprint == own => answered.map(|_| ()).map_err(|_| NO_ANSWER),
        Some(_) => Err("public_address_other"),
        None => Err(NO_ANSWER),
    }
}

/// Any other launcher checks the certificate as a browser does.
async fn trusted_answer(url: &str) -> Result<(), &'static str> {
    let client = http().build().map_err(|_| "public_address_no_answer")?;
    match client.get(url).send().await {
        Ok(_) => Ok(()),
        Err(error) => Err(match certificate_error(&error) {
            Some(
                CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. },
            ) => "public_address_name",
            Some(_) => "public_address_certificate",
            None => "public_address_no_answer",
        }),
    }
}

/// The TLS error inside a request's, however deep.
fn certificate_error<'error>(
    error: &'error (dyn std::error::Error + 'static),
) -> Option<&'error CertificateError> {
    let mut current = Some(error);
    while let Some(error) = current {
        // An I/O error does not list what it wraps as its source.
        let wrapped = error
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref);
        if let Some(wrapped) = wrapped
            && let Some(found) = certificate_error(wrapped)
        {
            return Some(found);
        }
        if let Some(rustls::Error::InvalidCertificate(error)) =
            error.downcast_ref::<rustls::Error>()
        {
            return Some(error);
        }
        current = error.source();
    }
    None
}

async fn clock(state: &AppState) -> Finding {
    let url = state
        .config
        .sources
        .test_url
        .as_deref()
        .unwrap_or(CLOCK_URL);
    let date = async {
        let response = http().build().ok()?.head(url).send().await.ok()?;
        let date = response.headers().get(reqwest::header::DATE)?;
        parse_date(date.to_str().ok()?)
    }
    .await;
    let Some(date) = date else {
        return Finding::new(CheckArea::Clock, CheckState::Warning, "clock_unknown");
    };
    let difference = (now_seconds() - date).abs();
    let (check_state, code) = if difference >= CLOCK_PROBLEM_SECONDS {
        (CheckState::Problem, "clock_off")
    } else if difference >= CLOCK_WARNING_SECONDS {
        (CheckState::Warning, "clock_off")
    } else {
        (CheckState::Ok, "clock_ok")
    };
    Finding::new(CheckArea::Clock, check_state, code)
        .with("seconds", Value::Number(difference))
        .detail("difference", difference)
}

/// Tests every service this run uses.
async fn services(state: &AppState) -> Vec<Finding> {
    let used = state.run.started_with.used.clone();
    let environment = state.run.environment.clone();
    let configured = tokio::task::spawn_blocking(move || {
        SettingService::ALL
            .into_iter()
            .filter_map(|service| {
                let config = config::read_service(service, merged(&used, &environment)).ok()??;
                Some((service, config))
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_else(|error| {
        tracing::error!(%error, "the service check thread failed");
        Vec::new()
    });
    let test_url = state.config.sources.test_url.as_deref();
    join_all(configured.into_iter().map(|(service, config)| async move {
        let tested = service_tests::test(service, Some(config), test_url).await;
        service_finding(service, tested)
    }))
    .await
}

fn service_finding(service: SettingService, tested: Tested) -> Finding {
    let (check_state, code) = match tested.outcome {
        TestOutcome::Works => (CheckState::Ok, "service_works"),
        TestOutcome::Refused => (CheckState::Problem, "service_refused"),
        TestOutcome::Unexpected => (CheckState::Problem, "service_unexpected"),
        TestOutcome::Unreachable | TestOutcome::NotConfigured => {
            (CheckState::Warning, "service_unreachable")
        }
    };
    let name = service.display_name();
    let mut finding = Finding::new(CheckArea::Service, check_state, code)
        .about(service.as_str(), name)
        .with("service", Value::Text(name.to_owned()));
    if tested.outcome != TestOutcome::Works {
        finding.fix = Some(service_tests::message_id(service, tested.outcome));
    }
    match tested.version {
        Some(version) => finding.detail("version", version),
        None => finding,
    }
}

/// Wake packets are broadcasts: they do not leave Docker's own network. In a
/// container with the host's network, the real network cards are visible.
async fn wake_on_lan() -> Finding {
    let is_bridged = tokio::task::spawn_blocking(|| {
        let is_container =
            Path::new("/.dockerenv").exists() || Path::new("/run/.containerenv").exists();
        let has_card = std::fs::read_dir("/sys/class/net")
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .any(|entry| entry.path().join("device").exists());
        is_container && !has_card
    })
    .await
    .unwrap_or(false);
    if is_bridged {
        Finding::new(
            CheckArea::WakeOnLan,
            CheckState::Warning,
            "wake_on_lan_bridge",
        )
    } else {
        Finding::new(CheckArea::WakeOnLan, CheckState::Ok, "wake_on_lan_ok")
    }
}

fn setting_label(name: &str, locale: Locale) -> String {
    if name == ACCESS_MODE {
        return translate(locale, "check-title-access_mode", &[]);
    }
    catalogue::find(name).map_or_else(
        || name.to_owned(),
        |definition| view::label(definition, locale),
    )
}

fn check(finding: &Finding, locale: Locale) -> DiagnosticCheck {
    let values: Vec<(&str, Value)> = finding
        .arguments
        .iter()
        .map(|(name, value)| {
            let value = match value {
                Value::Settings(names) => Value::Text(
                    names
                        .iter()
                        .map(|name| setting_label(name, locale))
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
                Value::Message(id) => Value::Text(translate(locale, id, &[])),
                value => value.clone(),
            };
            (*name, value)
        })
        .collect();
    let arguments: Vec<(&str, Argument<'_>)> = values
        .iter()
        .map(|(name, value)| {
            let argument = match value {
                Value::Text(text) => Argument::Text(text),
                Value::Number(number) => Argument::Number(*number),
                // Turned into text above.
                Value::Settings(_) | Value::Message(_) => Argument::Text(""),
            };
            (*name, argument)
        })
        .collect();
    let subject = finding.subject.as_deref().unwrap_or_default();
    let title = if finding.code == "storage_none" {
        "check-title-storage-none".to_owned()
    } else {
        format!("check-title-{}", area_id(finding.area))
    };
    let own_fix = format!("check-{}-fix", finding.code);
    let fix = finding
        .fix
        .or_else(|| has_message(&own_fix).then_some(own_fix.as_str()));
    DiagnosticCheck {
        id: finding.id.clone(),
        area: finding.area,
        state: finding.state,
        code: finding.code.clone(),
        title: translate(locale, &title, &[("subject", Argument::Text(subject))]),
        summary: translate(locale, &format!("check-{}", finding.code), &arguments),
        fix: fix.map(|id| translate(locale, id, &arguments)),
        details: finding
            .details
            .iter()
            .map(|(label, value)| CheckDetail {
                label: translate(locale, &format!("detail-{label}"), &[]),
                value: value.clone(),
            })
            .collect(),
    }
}

const fn severity(state: CheckState) -> u8 {
    match state {
        CheckState::Problem => 0,
        CheckState::Warning => 1,
        CheckState::Ok => 2,
    }
}

/// The findings in the reader's language, the worst first.
pub fn report(findings: &Findings, locale: Locale) -> DiagnosticsReport {
    let mut checks: Vec<DiagnosticCheck> = findings
        .findings
        .iter()
        .map(|finding| check(finding, locale))
        .collect();
    checks.sort_by_key(|check| severity(check.state));
    DiagnosticsReport {
        checked_at: findings.checked_at,
        state: checks.first().map_or(CheckState::Ok, |check| check.state),
        checks,
    }
}

/// People's names and addresses, to leave out of a text meant for others.
#[derive(Debug, Default)]
pub struct Private {
    pub names: Vec<String>,
    pub hosts: Vec<String>,
}

pub async fn private_values(state: &AppState) -> Result<Private, sqlx::Error> {
    let mut names = sqlx::query_scalar!(
        r#"SELECT username AS "name!: String" FROM owner
           UNION SELECT username FROM users
           UNION SELECT display_name FROM users
           UNION SELECT discord_name FROM users WHERE discord_name IS NOT NULL"#
    )
    .fetch_all(&state.pool)
    .await?;
    let effective = &state.run.started_with.effective;
    for name in [catalogue::QBITTORRENT_USERNAME, "screenscraper_user"] {
        names.extend(effective.get(name).map(str::to_owned));
    }
    Ok(Private {
        names,
        hosts: public_host(state).into_iter().collect(),
    })
}

const NAME: &str = "[name]";
const ADDRESS: &str = "[address]";

/// Leaves out names and addresses, on top of what the log leaves out.
fn anonymous(text: &str, private: &Private) -> String {
    let mut text = text.to_owned();
    for host in &private.hosts {
        text = text.replace(host.as_str(), ADDRESS);
    }
    for name in &private.names {
        text = replace_word(&text, name);
    }
    redact::each_word(&text, |word| {
        let bare = word.trim_end_matches(['.', ',', ';', ':']);
        let is_address = |text: &str| {
            text.parse::<std::net::IpAddr>().is_ok() || text.parse::<std::net::SocketAddr>().is_ok()
        };
        // `address=192.168.1.20` in log lines.
        let (label, value) = match bare.split_once('=') {
            Some((label, value)) => (format!("{label}="), value),
            None => (String::new(), bare),
        };
        if is_address(value) {
            return format!("{label}{ADDRESS}{}", &word[bare.len()..]);
        }
        without_home(word)
    })
}

/// Replaces `name` where it is not part of a longer word.
fn replace_word(text: &str, name: &str) -> String {
    if name.is_empty() {
        return text.to_owned();
    }
    let is_part = |character: Option<char>| character.is_some_and(char::is_alphanumeric);
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    let mut before = None;
    while let Some(start) = rest.find(name) {
        let end = start + name.len();
        let previous = rest[..start].chars().next_back().or(before);
        let is_whole = !is_part(previous) && !is_part(rest[end..].chars().next());
        result.push_str(&rest[..start]);
        result.push_str(if is_whole { NAME } else { name });
        before = rest[..end].chars().next_back();
        rest = &rest[end..];
    }
    result.push_str(rest);
    result
}

/// `/home/sam/games` names a person.
fn without_home(word: &str) -> String {
    for folder in ["/home/", "/Users/"] {
        if let Some(start) = word.find(folder) {
            let name = start + folder.len();
            let end = word[name..]
                .find('/')
                .map_or(word.len(), |length| name + length);
            if end > name {
                return format!("{}{NAME}{}", &word[..name], &word[end..]);
            }
        }
    }
    word.to_owned()
}

/// The report as text to paste somewhere public.
pub fn text(
    report: &DiagnosticsReport,
    logs: &Logs,
    private: &Private,
    running_seconds: i64,
    locale: Locale,
) -> String {
    let word = |id: &str| translate(locale, id, &[]);
    let clean = |text: &str| anonymous(&logs.clean(text), private);
    let minutes = translate(
        locale,
        "report-minutes",
        &[("minutes", Argument::Number(running_seconds.max(0) / 60))],
    );
    let mut lines = vec![
        format!("{} {}", word("report-title"), env!("CARGO_PKG_VERSION")),
        format!("{}: {}", word("report-checked"), utc(report.checked_at)),
        format!("{}: {minutes}", word("report-running")),
        String::new(),
    ];
    for check in &report.checks {
        let state = word(match check.state {
            CheckState::Ok => "report-ok",
            CheckState::Warning => "report-warning",
            CheckState::Problem => "report-problem",
        });
        lines.push(format!(
            "[{state}] {}: {} ({})",
            clean(&check.title),
            clean(&check.summary),
            check.code
        ));
        for detail in &check.details {
            lines.push(format!("  {}: {}", detail.label, clean(&detail.value)));
        }
    }
    lines.push(String::new());
    lines.push(word("report-log"));
    let recent = logs.recent(None, None);
    if recent.is_empty() {
        lines.push(word("report-log-none"));
    }
    lines.extend(recent.iter().take(REPORT_LOG_LINES).map(|line| {
        format!(
            "{} {} {}: {}",
            utc(line.at),
            match line.level {
                patina_core::depot_settings::LogLevel::Warning => "WARN",
                patina_core::depot_settings::LogLevel::Error => "ERROR",
            },
            line.source,
            clean(&line.message)
        )
    }));
    lines.push(String::new());
    lines.join("\n")
}

fn utc(seconds: i64) -> String {
    let (year, month, day) = patina_core::dates::civil_from_unix(seconds);
    let time = seconds.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        time / 3600,
        time % 3600 / 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_names_nobody() {
        let private = Private {
            names: vec!["sam".to_owned(), "Maxine D".to_owned()],
            hosts: vec!["depot.example.org".to_owned()],
        };
        for (text, clean) in [
            (
                "key created user=sam address=192.168.1.20",
                "key created user=[name] address=[address]",
            ),
            ("samples of Maxine D, sam.", "samples of [name], [name]."),
            (
                "could not reach https://depot.example.org:8787",
                "could not reach https://[address]:8787",
            ),
            (
                "folder=/home/max/games is gone",
                "folder=/home/[name]/games is gone",
            ),
            ("peer 10.0.0.1:443, ::1", "peer [address], [address]"),
        ] {
            assert_eq!(anonymous(text, &private), clean);
        }
    }

    #[test]
    fn every_finding_has_its_messages() {
        for id in [
            "start_ok",
            "start_left_out",
            "start_previous",
            "start_environment",
            "start_import",
            "start_public",
            "start_undone",
            "version_ok",
            "database_ok",
            "database_failed",
            "data_folder_ok",
            "data_folder_failed",
            "storage_ok",
            "storage_none",
            "storage_empty",
            "storage_missing",
            "storage_unreadable",
            "import_ok",
            "import_failed",
            "backup_ok",
            "backup_off",
            "backup_none",
            "backup_old",
            "backup_failed",
            "disk_ok",
            "disk_low",
            "public_address_ok",
            "public_address_none",
            "public_address_loopback",
            "public_address_no_answer",
            "public_address_other",
            "public_address_name",
            "public_address_certificate",
            "access_mode_ok",
            "access_mode_waiting",
            "access_mode_address",
            "clock_ok",
            "clock_off",
            "clock_unknown",
            "secrets_ok",
            "secrets_unreadable",
            "secrets_no_key",
            "environment_ok",
            "environment_overridden",
            "service_works",
            "service_refused",
            "service_unreachable",
            "service_unexpected",
            "discord_bot_ok",
            "discord_bot_offline",
            "wake_on_lan_ok",
            "wake_on_lan_bridge",
        ] {
            assert!(has_message(&format!("check-{id}")), "{id}");
            let is_fine = id.ends_with("_ok")
                || id == "service_works"
                || id == "environment_overridden"
                || id.starts_with("service_");
            assert!(is_fine || has_message(&format!("check-{id}-fix")), "{id}");
        }
        for service in SettingService::ALL {
            for outcome in [
                TestOutcome::Works,
                TestOutcome::Refused,
                TestOutcome::Unreachable,
                TestOutcome::NotConfigured,
                TestOutcome::Unexpected,
            ] {
                assert!(has_message(service_tests::message_id(service, outcome)));
            }
        }
    }

    #[test]
    fn finds_the_certificate_error_inside_an_io_error() {
        let tls = rustls::Error::InvalidCertificate(CertificateError::NotValidForName);
        let error = std::io::Error::other(tls);
        assert_eq!(
            certificate_error(&error),
            Some(&CertificateError::NotValidForName)
        );
    }
}
