//! Makes the lookups launchers ask for at IGDB, SteamGridDB, Steam,
//! RetroAchievements and mod.io, with the owner's keys. Every request comes
//! from the closed list in `patina_core::sources`; keys are added here, and
//! errors are reported without their URL, since some keys travel in it.

use std::time::{Duration, Instant};

use patina_core::sources::{DepotSources, Service, SourceAnswer, SourceRequest};
use reqwest::{RequestBuilder, StatusCode};
use serde::Deserialize;
use tokio::sync::Mutex;

use crate::config::{IgdbKeys, SourcesConfig};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(45);
/// RetroAchievements' game lists with their hashes are the largest answers.
const MAX_BODY_BYTES: usize = 24 * 1024 * 1024;
const TWITCH_TOKEN_URL: &str = "https://id.twitch.tv/oauth2/token";
/// IGDB's token is renewed this long before it ends.
const TOKEN_MARGIN: Duration = Duration::from_secs(60 * 60);

struct IgdbToken {
    token: String,
    valid_until: Instant,
}

pub struct Sources {
    client: reqwest::Client,
    igdb_token: Mutex<Option<IgdbToken>>,
    /// When each service was last asked, in [`slot`] order.
    last_asked: [Mutex<Option<Instant>>; 5],
}

impl Default for Sources {
    fn default() -> Self {
        Self {
            client: reqwest::Client::builder()
                .user_agent("Patina")
                .connect_timeout(CONNECT_TIMEOUT)
                .timeout(REQUEST_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("a client with static settings builds"),
            igdb_token: Mutex::default(),
            last_asked: Default::default(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error("no answer: {0}")]
    Network(reqwest::Error),
    #[error("the service answered {0}")]
    Status(StatusCode),
    #[error("the answer is too large or not text")]
    Unexpected,
}

impl From<reqwest::Error> for SourceError {
    fn from(error: reqwest::Error) -> Self {
        Self::Network(error.without_url())
    }
}

/// The least time between two requests to a service, and its slot.
fn slot(service: Service) -> (usize, Duration) {
    match service {
        // IGDB allows four requests per second.
        Service::Igdb => (0, Duration::from_millis(260)),
        Service::SteamGridDb => (1, Duration::from_millis(100)),
        Service::Steam => (2, Duration::from_millis(100)),
        Service::RetroAchievements => (3, Duration::from_millis(250)),
        Service::Modio => (4, Duration::from_millis(250)),
    }
}

pub fn available(config: &SourcesConfig) -> DepotSources {
    DepotSources {
        igdb: config.igdb.is_some(),
        steamgriddb: config.steamgriddb.is_some(),
        steam: config.steam.is_some(),
        retroachievements: config.retroachievements.is_some(),
        modio: config.modio.is_some(),
    }
}

impl Sources {
    async fn turn(&self, service: Service) {
        let (index, spacing) = slot(service);
        let mut last = self.last_asked[index].lock().await;
        if let Some(previous) = *last {
            tokio::time::sleep_until((previous + spacing).into()).await;
        }
        *last = Some(Instant::now());
    }

    async fn igdb_token(
        &self,
        config: &SourcesConfig,
        keys: &IgdbKeys,
    ) -> Result<String, SourceError> {
        #[derive(Deserialize)]
        struct Reply {
            access_token: String,
            /// Seconds.
            expires_in: u64,
        }
        let mut kept = self.igdb_token.lock().await;
        if let Some(token) = kept
            .as_ref()
            .filter(|kept| Instant::now() < kept.valid_until)
        {
            return Ok(token.token.clone());
        }
        let url = match &config.test_url {
            Some(base) => format!("{base}/token"),
            None => TWITCH_TOKEN_URL.to_owned(),
        };
        let response = self
            .client
            .post(url)
            .form(&[
                ("client_id", keys.client_id.as_str()),
                ("client_secret", keys.client_secret.expose()),
                ("grant_type", "client_credentials"),
            ])
            .send()
            .await?;
        match response.status() {
            status if status.is_success() => {}
            // Twitch answers 400 for a wrong id and 403 for a wrong secret.
            StatusCode::BAD_REQUEST => return Err(SourceError::Status(StatusCode::UNAUTHORIZED)),
            status => return Err(SourceError::Status(status)),
        }
        let reply: Reply = response.json().await?;
        let lasts = Duration::from_secs(reply.expires_in).saturating_sub(TOKEN_MARGIN);
        *kept = Some(IgdbToken {
            token: reply.access_token.clone(),
            valid_until: Instant::now() + lasts,
        });
        Ok(reply.access_token)
    }

    /// Adds the service's key; `None` when the owner set none.
    async fn with_key(
        &self,
        config: &SourcesConfig,
        service: Service,
        request: RequestBuilder,
    ) -> Result<Option<RequestBuilder>, SourceError> {
        Ok(match service {
            Service::Igdb => match &config.igdb {
                Some(keys) => {
                    let token = self.igdb_token(config, keys).await?;
                    Some(
                        request
                            .header("Client-ID", &keys.client_id)
                            .bearer_auth(token),
                    )
                }
                None => None,
            },
            Service::SteamGridDb => config
                .steamgriddb
                .as_ref()
                .map(|key| request.bearer_auth(key.expose())),
            Service::Steam => config
                .steam
                .as_ref()
                .map(|key| request.query(&[("key", key.expose())])),
            Service::RetroAchievements => config
                .retroachievements
                .as_ref()
                .map(|key| request.query(&[("y", key.expose())])),
            Service::Modio => config
                .modio
                .as_ref()
                .map(|key| request.query(&[("api_key", key.expose())])),
        })
    }

    async fn ask(
        &self,
        config: &SourcesConfig,
        request: &SourceRequest,
    ) -> Result<SourceAnswer, SourceError> {
        let service = request.service();
        let upstream = request.upstream();
        let base = config.test_url.as_deref().unwrap_or(service.api_url());
        let url = format!("{base}{}", upstream.path);
        let builder = match upstream.body {
            Some(body) => self.client.post(url).body(body),
            None => self.client.get(url).query(&upstream.query),
        };
        let Some(builder) = self.with_key(config, service, builder).await? else {
            return Ok(SourceAnswer::NotConfigured);
        };
        self.turn(service).await;
        let response = builder.send().await?;
        match response.status() {
            status if status.is_success() => {}
            StatusCode::NOT_FOUND => return Ok(SourceAnswer::NotFound),
            // Steam says this way that the player keeps game details private.
            StatusCode::FORBIDDEN if matches!(request, SourceRequest::SteamUnlocks { .. }) => {
                return Ok(SourceAnswer::Private);
            }
            status => return Err(SourceError::Status(status)),
        }
        let body = read_capped(response).await?;
        Ok(SourceAnswer::Found { body })
    }

    /// The service's answer with its failure kept apart, to test a key.
    pub async fn check(
        &self,
        config: &SourcesConfig,
        request: &SourceRequest,
    ) -> Result<SourceAnswer, SourceError> {
        self.ask(config, request).await
    }

    /// The service's answer. Failures are logged here, without keys, account
    /// ids or addresses.
    pub async fn lookup(&self, config: &SourcesConfig, request: &SourceRequest) -> SourceAnswer {
        match self.ask(config, request).await {
            Ok(answer) => answer,
            Err(error) => {
                let service = request.service();
                tracing::warn!(?service, %error, "an outside lookup failed");
                match error {
                    SourceError::Status(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) => {
                        if service == Service::Igdb {
                            *self.igdb_token.lock().await = None;
                        }
                        SourceAnswer::Refused
                    }
                    _ => SourceAnswer::Unavailable,
                }
            }
        }
    }
}

async fn read_capped(response: reqwest::Response) -> Result<String, SourceError> {
    use futures_util::StreamExt;

    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if body.len() + chunk.len() > MAX_BODY_BYTES {
            return Err(SourceError::Unexpected);
        }
        body.extend_from_slice(&chunk);
    }
    String::from_utf8(body).map_err(|_| SourceError::Unexpected)
}
