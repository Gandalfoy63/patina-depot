//! Fetches a game's cover, hero and logo from the services' own image hosts
//! and keeps them in the data folder.

use std::path::{Path, PathBuf};

use crate::recognise::{art_folder, image_extension};
use crate::state::AppState;

/// Pictures are only fetched from here.
const IMAGE_HOSTS: &[&str] = &[
    "shared.akamai.steamstatic.com",
    "images.igdb.com",
    "cdn2.steamgriddb.com",
    "cdn.steamgriddb.com",
];
const MAX_IMAGE_BYTES: usize = 12 * 1024 * 1024;

/// Addresses to try for each picture, best first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PictureUrls {
    pub cover: Vec<String>,
    pub hero: Vec<String>,
    pub logo: Vec<String>,
}

impl PictureUrls {
    pub fn add(&mut self, others: Self) {
        self.cover.extend(others.cover);
        self.hero.extend(others.hero);
        self.logo.extend(others.logo);
    }
}

/// The file names of the pictures saved for a game.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedPictures {
    pub cover: Option<String>,
    pub hero: Option<String>,
    pub logo: Option<String>,
    /// A picture is there, but its host did not answer.
    pub is_incomplete: bool,
}

pub async fn read_capped(mut response: reqwest::Response, limit: usize) -> Option<Vec<u8>> {
    if !response.status().is_success() {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > limit {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

/// The address to fetch, when it is one of the image hosts'.
fn allowed(state: &AppState, url: &str) -> Option<reqwest::Url> {
    let url = checked(url)?;
    match &state.config.sources.test_url {
        Some(base) => reqwest::Url::parse(&format!("{base}{}", url.path())).ok(),
        None => Some(url),
    }
}

fn checked(url: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(url).ok()?;
    let is_allowed = url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url
            .host_str()
            .is_some_and(|host| IMAGE_HOSTS.contains(&host));
    is_allowed.then_some(url)
}

enum Fetched {
    Saved(String),
    Missing,
    /// The host did not answer: worth another try.
    Down,
}

async fn fetch_first(state: &AppState, urls: &[String], folder: &Path, name: &str) -> Fetched {
    let mut is_down = false;
    for url in urls.iter().filter_map(|url| allowed(state, url)) {
        let response = match state.recogniser.http().get(url).send().await {
            Ok(response) => response,
            Err(error) => {
                tracing::warn!(error = %error.without_url(), "an image host did not answer");
                is_down = true;
                continue;
            }
        };
        let status = response.status();
        if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            is_down = true;
            continue;
        }
        let Some(bytes) = read_capped(response, MAX_IMAGE_BYTES).await else {
            continue;
        };
        let Some(extension) = image_extension(&bytes) else {
            continue;
        };
        let file = format!("{name}.{extension}");
        let saved = async {
            tokio::fs::create_dir_all(folder).await?;
            let partial = folder.join(format!(".{file}"));
            tokio::fs::write(&partial, &bytes).await?;
            tokio::fs::rename(&partial, folder.join(&file)).await
        };
        return match saved.await {
            Ok(()) => Fetched::Saved(file),
            Err(error) => {
                tracing::warn!(%error, "could not save a game's picture");
                Fetched::Down
            }
        };
    }
    if is_down {
        Fetched::Down
    } else {
        Fetched::Missing
    }
}

/// Saves the first picture of each kind that can be fetched. The names hold
/// `revision`, so a lookup the owner's choice overtook never replaces the
/// pictures of that choice.
pub async fn fetch(
    state: &AppState,
    family_id: &str,
    revision: i64,
    urls: &PictureUrls,
) -> SavedPictures {
    let mut saved = SavedPictures::default();
    let Some(folder) = art_folder(&state.config.data_dir, family_id) else {
        return saved;
    };
    for (kind, urls) in [
        ("cover", &urls.cover),
        ("hero", &urls.hero),
        ("logo", &urls.logo),
    ] {
        let name = format!("{kind}-{revision}");
        let file = match fetch_first(state, urls, &folder, &name).await {
            Fetched::Saved(file) => Some(file),
            Fetched::Missing => None,
            Fetched::Down => {
                saved.is_incomplete = true;
                None
            }
        };
        match kind {
            "cover" => saved.cover = file,
            "hero" => saved.hero = file,
            _ => saved.logo = file,
        }
    }
    saved
}

/// The revision in a picture's file name. Files from before revisions have
/// none.
fn revision_of(file: &str) -> i64 {
    file.trim_start_matches('.')
        .split_once('-')
        .and_then(|(_, rest)| rest.split('.').next())
        .and_then(|revision| revision.parse().ok())
        .unwrap_or(-1)
}

/// Removes the pictures a game no longer shows. A later choice's, still
/// being fetched, stay.
pub async fn remove_others(state: &AppState, family_id: &str, revision: i64, shown: Vec<String>) {
    let Some(folder) = art_folder(&state.config.data_dir, family_id) else {
        return;
    };
    let removed = tokio::task::spawn_blocking(move || remove_blocking(&folder, revision, &shown));
    match removed.await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::warn!(%error, "could not remove a game's old pictures"),
        Err(error) => tracing::error!(%error, "removing old pictures failed"),
    }
}

fn remove_blocking(folder: &PathBuf, revision: i64, shown: &[String]) -> std::io::Result<()> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_kept = shown.contains(&name) || revision_of(&name) > revision;
        if !is_kept && entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_come_only_from_known_hosts() {
        assert!(checked("https://images.igdb.com/a.jpg").is_some());
        for refused in [
            "http://images.igdb.com/a.jpg",
            "https://images.igdb.com.example.org/a.jpg",
            "https://images.igdb.com:8443/a.jpg",
            "https://user@images.igdb.com/a.jpg",
            "https://192.168.1.1/a.jpg",
            "file:///etc/passwd",
        ] {
            assert!(checked(refused).is_none(), "{refused}");
        }
    }

    #[test]
    fn only_the_shown_and_later_pictures_stay() {
        let folder = tempfile::tempdir().unwrap();
        for name in [
            "cover.jpg",
            "cover-1.jpg",
            "cover-2.jpg",
            "hero-2.jpg",
            ".hero-3.jpg",
        ] {
            std::fs::write(folder.path().join(name), b"x").unwrap();
        }
        remove_blocking(&folder.path().to_owned(), 2, &["cover-2.jpg".to_owned()]).unwrap();
        let mut left: Vec<_> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, [".hero-3.jpg", "cover-2.jpg"]);
    }
}
