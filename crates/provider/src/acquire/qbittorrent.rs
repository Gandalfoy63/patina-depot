//! qBittorrent's WebUI API (v2). Signs in with an API key (qBittorrent
//! 5.2 and later) or a username and password, adds torrents in the
//! Depot's category with a tag per request, and reads their progress.

use std::time::Duration;

use reqwest::StatusCode;
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use tokio::sync::Mutex;

use crate::acquire::search::{Torrent, without_url};
use crate::config::{QbittorrentAuth, QbittorrentConfig};

const TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_ANSWER_BYTES: usize = 8 * 1024 * 1024;
const TAG_PREFIX: &str = "patina-request-";

#[derive(Debug, thiserror::Error)]
pub enum QbittorrentError {
    #[error("qBittorrent did not answer: {0}")]
    Unreachable(String),
    #[error("qBittorrent refused the login")]
    Refused,
    #[error("qBittorrent refused the torrent")]
    Rejected,
    #[error("qBittorrent answered something unreadable: {0}")]
    Unreadable(String),
}

/// A torrent as qBittorrent lists it.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct TorrentInfo {
    pub hash: String,
    pub name: String,
    /// 0 to 1.
    pub progress: f64,
    pub state: String,
    /// The file or folder, as qBittorrent sees the disk.
    #[serde(default)]
    pub content_path: String,
    /// Of the files chosen in it.
    #[serde(default)]
    pub size: u64,
    /// Separated by commas.
    #[serde(default)]
    pub tags: String,
}

impl TorrentInfo {
    /// Downloaded in full, whatever it does next (seeding, queued, paused).
    pub fn is_complete(&self) -> bool {
        self.progress >= 1.0
            && matches!(
                self.state.as_str(),
                "uploading"
                    | "stalledUP"
                    | "pausedUP"
                    | "stoppedUP"
                    | "queuedUP"
                    | "forcedUP"
                    | "checkingUP"
            )
    }

    /// Whether the Depot added it for a request.
    pub fn is_for_request(&self) -> bool {
        self.tags
            .split(',')
            .any(|tag| tag.trim().starts_with(TAG_PREFIX))
    }

    pub fn has_failed(&self) -> bool {
        matches!(self.state.as_str(), "error" | "missingFiles")
    }
}

pub fn tag_for(request_id: i64) -> String {
    format!("{TAG_PREFIX}{request_id}")
}

pub struct Qbittorrent {
    http: reqwest::Client,
    config: QbittorrentConfig,
    /// The session cookie (`SID=...`) after a password login.
    session: Mutex<Option<String>>,
}

impl Qbittorrent {
    pub fn new(config: QbittorrentConfig) -> Self {
        Self {
            http: reqwest::Client::builder()
                .user_agent(concat!("Patina-Depot/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(CONNECT_TIMEOUT)
                .timeout(TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("a client with static settings builds"),
            config,
            session: Mutex::new(None),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api/v2/{path}", self.config.url)
    }

    async fn login(&self) -> Result<String, QbittorrentError> {
        let QbittorrentAuth::Password { username, password } = &self.config.auth else {
            return Err(QbittorrentError::Refused);
        };
        let response = self
            .http
            .post(self.url("auth/login"))
            // qBittorrent checks these against its own address.
            .header(reqwest::header::REFERER, &self.config.url)
            .header(reqwest::header::ORIGIN, &self.config.url)
            .form(&[
                ("username", username.as_str()),
                ("password", password.expose()),
            ])
            .send()
            .await
            .map_err(|error| QbittorrentError::Unreachable(without_url(&error)))?;
        if matches!(
            response.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ) {
            return Err(QbittorrentError::Refused);
        }
        let cookie = response
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .filter_map(|value| value.split(';').next())
            .find(|pair| pair.starts_with("SID=") || pair.starts_with("QBT_SID_"))
            .map(str::to_owned);
        // Before 5.2 a refused login is a 200 with "Fails." and no cookie.
        cookie.ok_or(QbittorrentError::Refused)
    }

    /// Sends a request with the key or the session, signing in again once
    /// when the session expired.
    async fn send(
        &self,
        build: impl Fn() -> reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, QbittorrentError> {
        for attempt in 0..2 {
            let mut request = build()
                .header(reqwest::header::REFERER, &self.config.url)
                .header(reqwest::header::ORIGIN, &self.config.url);
            match &self.config.auth {
                QbittorrentAuth::ApiKey(key) => request = request.bearer_auth(key.expose()),
                QbittorrentAuth::Password { .. } => {
                    let mut session = self.session.lock().await;
                    if session.is_none() {
                        *session = Some(self.login().await?);
                    }
                    if let Some(cookie) = session.as_deref() {
                        request = request.header(reqwest::header::COOKIE, cookie);
                    }
                }
            }
            let response = request
                .send()
                .await
                .map_err(|error| QbittorrentError::Unreachable(without_url(&error)))?;
            let is_expired = matches!(
                response.status(),
                StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED
            );
            if !is_expired {
                return Ok(response);
            }
            if attempt == 0 && matches!(self.config.auth, QbittorrentAuth::Password { .. }) {
                *self.session.lock().await = None;
                continue;
            }
            return Err(QbittorrentError::Refused);
        }
        Err(QbittorrentError::Refused)
    }

    pub async fn version(&self) -> Result<String, QbittorrentError> {
        let response = self.send(|| self.http.get(self.url("app/version"))).await?;
        if !response.status().is_success() {
            return Err(QbittorrentError::Unreachable(format!(
                "status {}",
                response.status()
            )));
        }
        let text = read_text(response).await?;
        Ok(text.trim().chars().take(32).collect())
    }

    /// Creates the Depot's category; one that exists already is fine.
    pub async fn ensure_category(&self) -> Result<(), QbittorrentError> {
        let category = self.config.category.clone();
        let response = self
            .send(|| {
                self.http
                    .post(self.url("torrents/createCategory"))
                    .form(&[("category", category.as_str()), ("savePath", "")])
            })
            .await?;
        match response.status() {
            status if status.is_success() => Ok(()),
            StatusCode::CONFLICT => Ok(()),
            status => Err(QbittorrentError::Unreachable(format!("status {status}"))),
        }
    }

    pub async fn add(&self, torrent: &Torrent, request_id: i64) -> Result<(), QbittorrentError> {
        let tag = tag_for(request_id);
        let category = self.config.category.clone();
        let response = self
            .send(|| {
                let form = Form::new()
                    .text("category", category.clone())
                    .text("tags", tag.clone());
                let form = match torrent {
                    Torrent::Magnet(magnet) => form.text("urls", magnet.clone()),
                    Torrent::File(bytes) => form.part(
                        "torrents",
                        Part::bytes(bytes.clone())
                            .file_name("release.torrent")
                            .mime_str("application/x-bittorrent")
                            .expect("a static MIME type parses"),
                    ),
                };
                self.http.post(self.url("torrents/add")).multipart(form)
            })
            .await?;
        let status = response.status();
        let text = read_text(response).await.unwrap_or_default();
        if status == StatusCode::UNSUPPORTED_MEDIA_TYPE
            || status == StatusCode::CONFLICT
            || text.trim() == "Fails."
        {
            return Err(QbittorrentError::Rejected);
        }
        if !status.is_success() {
            return Err(QbittorrentError::Unreachable(format!("status {status}")));
        }
        Ok(())
    }

    /// The torrents tagged for a request; normally one.
    pub async fn for_request(&self, request_id: i64) -> Result<Vec<TorrentInfo>, QbittorrentError> {
        let tag = tag_for(request_id);
        self.list(&[("category", &self.config.category), ("tag", &tag)])
            .await
    }

    /// Every torrent, whoever added it.
    pub async fn all(&self) -> Result<Vec<TorrentInfo>, QbittorrentError> {
        self.list(&[]).await
    }

    /// Takes a torrent off the list. Its files stay where they are.
    pub async fn forget(&self, hash: &str) -> Result<(), QbittorrentError> {
        let response = self
            .send(|| {
                self.http
                    .post(self.url("torrents/delete"))
                    .form(&[("hashes", hash), ("deleteFiles", "false")])
            })
            .await?;
        match response.status() {
            status if status.is_success() => Ok(()),
            status => Err(QbittorrentError::Unreachable(format!("status {status}"))),
        }
    }

    async fn list(&self, filter: &[(&str, &str)]) -> Result<Vec<TorrentInfo>, QbittorrentError> {
        let response = self
            .send(|| self.http.get(self.url("torrents/info")).query(filter))
            .await?;
        if !response.status().is_success() {
            return Err(QbittorrentError::Unreachable(format!(
                "status {}",
                response.status()
            )));
        }
        let text = read_text(response).await?;
        serde_json::from_str(&text).map_err(|error| QbittorrentError::Unreadable(error.to_string()))
    }
}

async fn read_text(mut response: reqwest::Response) -> Result<String, QbittorrentError> {
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| QbittorrentError::Unreachable(without_url(&error)))?
    {
        if body.len() + chunk.len() > MAX_ANSWER_BYTES {
            return Err(QbittorrentError::Unreadable(
                "the answer is too large".to_owned(),
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_torrent_states() {
        let listed: Vec<TorrentInfo> = serde_json::from_str(
            r#"[{"hash":"abc","name":"Celeste-PLAZA","progress":1,"state":"stalledUP",
                "content_path":"/downloads/Celeste-PLAZA","size":1,"num_seeds":3},
               {"hash":"def","name":"Other","progress":0.42,"state":"downloading"},
               {"hash":"ghi","name":"Broken","progress":0.1,"state":"missingFiles"}]"#,
        )
        .unwrap();
        assert!(listed[0].is_complete());
        assert!(!listed[1].is_complete() && !listed[1].has_failed());
        assert!(listed[2].has_failed());
        assert_eq!(listed[1].content_path, "");
        assert_eq!(tag_for(7), "patina-request-7");
    }
}
