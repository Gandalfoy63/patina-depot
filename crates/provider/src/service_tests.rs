//! Tests one outside service with the clients the Depot uses it with. What
//! a service answers is reduced to an outcome: its own messages can repeat
//! a key, and are neither shown nor logged.

use std::time::Duration;

use patina_core::depot_settings::{ServiceTestResult, SettingService, TestOutcome};
use patina_core::scans::ScanUnavailable;
use patina_core::sources::{SourceAnswer, SourceRequest};
use reqwest::StatusCode;

use crate::acquire::qbittorrent::{Qbittorrent, QbittorrentError};
use crate::acquire::search::{SearchError, Searcher};
use crate::config::{self, SearchConfig, Secret, ServiceConfig};
use crate::i18n::{Argument, Locale, translate};
use crate::itad::ItadError;
use crate::screenscraper::ScreenScraperError;
use crate::sources::{SourceError, Sources};

/// A person waits for the answer.
const TEST_TIMEOUT: Duration = Duration::from_secs(20);
/// Every service has this game.
const TEST_TITLE: &str = "Portal";
/// A public profile Valve's own documentation uses.
const TEST_STEAM_ID: &str = "76561197960435530";
/// The example in RetroAchievements' API documentation.
const TEST_RETRO_USER: &str = "MaxMilyin";
const MAX_VERSION_CHARS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tested {
    pub outcome: TestOutcome,
    pub version: Option<String>,
}

impl From<TestOutcome> for Tested {
    fn from(outcome: TestOutcome) -> Self {
        Self {
            outcome,
            version: None,
        }
    }
}

type Outcome = Result<Option<String>, TestOutcome>;

/// Asks the service. `test_url` takes the place of the services' own
/// addresses in tests.
pub async fn test(
    service: SettingService,
    config: Option<ServiceConfig>,
    test_url: Option<&str>,
) -> Tested {
    let Some(config) = config else {
        return TestOutcome::NotConfigured.into();
    };
    let asked = tokio::time::timeout(TEST_TIMEOUT, ask(service, config, test_url)).await;
    match asked {
        Ok(Ok(version)) => Tested {
            outcome: TestOutcome::Works,
            version: version.map(|version| {
                version
                    .chars()
                    .filter(|character| !character.is_control())
                    .take(MAX_VERSION_CHARS)
                    .collect()
            }),
        },
        Ok(Err(outcome)) => outcome.into(),
        Err(_) => TestOutcome::Unreachable.into(),
    }
}

async fn ask(service: SettingService, config: ServiceConfig, test_url: Option<&str>) -> Outcome {
    match config {
        ServiceConfig::Lookup(mut sources) => {
            sources.test_url = test_url.map(str::to_owned);
            let request = match service {
                SettingService::Igdb => SourceRequest::IgdbSeries {
                    name: TEST_TITLE.to_owned(),
                },
                SettingService::SteamGridDb => SourceRequest::SteamGridSearch {
                    title: TEST_TITLE.to_owned(),
                },
                SettingService::Steam => SourceRequest::SteamPlayer {
                    steam_id: TEST_STEAM_ID.to_owned(),
                },
                SettingService::RetroAchievements => SourceRequest::RetroUser {
                    user: TEST_RETRO_USER.to_owned(),
                },
                _ => SourceRequest::ModioGames {
                    query: TEST_TITLE.to_owned(),
                },
            };
            // Its own client: a kept IGDB token would hide a wrong secret.
            match Sources::default().check(&sources, &request).await {
                Ok(SourceAnswer::Found { body }) => {
                    serde_json::from_str::<serde_json::Value>(&body)
                        .map(|_| None)
                        .map_err(|_| TestOutcome::Unexpected)
                }
                Ok(SourceAnswer::NotConfigured) => Err(TestOutcome::NotConfigured),
                Ok(_) => Err(TestOutcome::Unexpected),
                Err(SourceError::Network(error)) => Err(network(&error)),
                Err(SourceError::Status(status)) => Err(refusal(status)),
                Err(SourceError::Unexpected) => Err(TestOutcome::Unexpected),
            }
        }
        ServiceConfig::Itad(mut itad) => {
            if let Some(url) = test_url {
                itad.api_url = url.to_owned();
            }
            match crate::itad::check(&itad).await {
                Ok(()) => Ok(None),
                Err(ItadError::Network(error)) => Err(network(&error)),
                Err(ItadError::Status(status)) => Err(refusal(status)),
                Err(ItadError::Unexpected) => Err(TestOutcome::Unexpected),
            }
        }
        ServiceConfig::ScreenScraper(mut account) => {
            if let Some(url) = test_url {
                account.api_url = url.to_owned();
            }
            match crate::screenscraper::check(&account).await {
                Ok(()) => Ok(None),
                Err(ScreenScraperError::Network(error)) => Err(network(&error)),
                Err(ScreenScraperError::Unavailable(ScanUnavailable::Refused)) => {
                    Err(TestOutcome::Refused)
                }
                // Closed to this level of account, or today's quota is used:
                // the account itself is right.
                Err(ScreenScraperError::Unavailable(_)) => Err(TestOutcome::Unreachable),
                Err(_) => Err(TestOutcome::Unexpected),
            }
        }
        ServiceConfig::Search(search) => {
            let is_prowlarr = search.prowlarr.is_some();
            let searcher = Searcher::new(search);
            if is_prowlarr {
                searcher.check_prowlarr().await.map_err(search_failure)
            } else {
                searcher
                    .check_feeds()
                    .await
                    .map(|()| None)
                    .map_err(search_failure)
            }
        }
        ServiceConfig::FlareSolverr(url) => Searcher::new(SearchConfig {
            flaresolverr_url: Some(url),
            ..SearchConfig::default()
        })
        .check_flaresolverr()
        .await
        .map_err(search_failure),
        ServiceConfig::Qbittorrent(client) => match Qbittorrent::new(client).version().await {
            Ok(version) => {
                let mut characters = version.chars();
                let is_version = characters.next() == Some('v')
                    && characters.next().is_some_and(|next| next.is_ascii_digit());
                if is_version {
                    Ok(Some(version))
                } else {
                    Err(TestOutcome::Unexpected)
                }
            }
            Err(QbittorrentError::Refused) => Err(TestOutcome::Refused),
            Err(QbittorrentError::Unreachable(_)) => Err(TestOutcome::Unreachable),
            Err(QbittorrentError::Rejected | QbittorrentError::Unreadable(_)) => {
                Err(TestOutcome::Unexpected)
            }
        },
        ServiceConfig::DiscordBot(token) => {
            discord(&token, test_url.unwrap_or(config::DISCORD_API)).await
        }
    }
}

async fn discord(token: &Secret, base: &str) -> Outcome {
    let client = reqwest::Client::builder()
        .user_agent("Patina")
        .timeout(TEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("a client with static settings builds");
    let response = client
        .get(format!("{base}/users/@me"))
        .header(
            reqwest::header::AUTHORIZATION,
            format!("Bot {}", token.expose()),
        )
        .send()
        .await
        .map_err(|error| network(&error))?;
    if !response.status().is_success() {
        return Err(refusal(response.status()));
    }
    let bot: serde_json::Value = response.json().await.map_err(|error| network(&error))?;
    if bot.get("id").is_some_and(serde_json::Value::is_string) {
        Ok(None)
    } else {
        Err(TestOutcome::Unexpected)
    }
}

fn network(error: &reqwest::Error) -> TestOutcome {
    // It answered, with something else. A token with characters no header
    // takes fails before it is sent, and is no key either.
    if error.is_decode() {
        TestOutcome::Unexpected
    } else if error.is_builder() {
        TestOutcome::Refused
    } else {
        TestOutcome::Unreachable
    }
}

fn refusal(status: StatusCode) -> TestOutcome {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => TestOutcome::Refused,
        StatusCode::TOO_MANY_REQUESTS => TestOutcome::Unreachable,
        status if status.is_server_error() => TestOutcome::Unreachable,
        _ => TestOutcome::Unexpected,
    }
}

fn search_failure(error: SearchError) -> TestOutcome {
    match error {
        SearchError::Refused => TestOutcome::Refused,
        SearchError::Unreachable(_) => TestOutcome::Unreachable,
        SearchError::Unreadable(_) => TestOutcome::Unexpected,
    }
}

/// Runs at the owner's own address, where the advice differs.
const fn is_local(service: SettingService) -> bool {
    matches!(
        service,
        SettingService::Prowlarr
            | SettingService::Torznab
            | SettingService::FlareSolverr
            | SettingService::Qbittorrent
    )
}

/// The message of an outcome: one sentence that says what to do.
pub const fn message_id(service: SettingService, outcome: TestOutcome) -> &'static str {
    match outcome {
        TestOutcome::Works => "test-works",
        TestOutcome::Refused => match service {
            SettingService::ScreenScraper | SettingService::Qbittorrent => "test-refused-login",
            _ => "test-refused",
        },
        TestOutcome::Unreachable if is_local(service) => "test-unreachable-local",
        TestOutcome::Unreachable => "test-unreachable",
        TestOutcome::NotConfigured => "test-not_configured",
        TestOutcome::Unexpected if is_local(service) => "test-unexpected-local",
        TestOutcome::Unexpected => "test-unexpected",
    }
}

pub fn result(service: SettingService, tested: Tested, locale: Locale) -> ServiceTestResult {
    ServiceTestResult {
        service,
        outcome: tested.outcome,
        message: translate(
            locale,
            message_id(service, tested.outcome),
            &[("service", Argument::Text(service.display_name()))],
        ),
        version: tested.version,
    }
}
