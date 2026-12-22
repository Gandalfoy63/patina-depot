//! The IsThereAnyDeal client (section 8.16), from its OpenAPI description
//! (github.com/IsThereAnyDeal/API, `dist/openapi.yaml`). The Depot makes
//! every request with the owner's key, sent in the `ITAD-API-Key` header so
//! it never sits in a URL or a log line.

use std::time::{Duration, Instant};

use patina_core::dates::parse_iso_datetime;
use patina_core::prices::{HISTORY_DAYS, MAX_POINTS, PriceHistory, PricePoint, PriceQuery};
use reqwest::{StatusCode, Url};
use serde::Deserialize;
use tokio::sync::Mutex;

use crate::config::ItadConfig;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
/// IsThereAnyDeal allows bursts within 1000 requests in five minutes;
/// spacing keeps a busy Depot well under it.
const REQUEST_SPACING: Duration = Duration::from_millis(400);
const KEY_HEADER: &str = "ITAD-API-Key";
const PAGE_URL: &str = "https://isthereanydeal.com/game";
const MAX_SLUG_CHARS: usize = 200;
const SECONDS_PER_DAY: i64 = 86_400;

/// One request at a time, at most one every [`REQUEST_SPACING`].
#[derive(Default)]
pub struct Throttle(Mutex<Option<Instant>>);

impl Throttle {
    async fn turn(&self) -> tokio::sync::MutexGuard<'_, Option<Instant>> {
        let mut last = self.0.lock().await;
        if let Some(previous) = *last {
            tokio::time::sleep_until((previous + REQUEST_SPACING).into()).await;
        }
        *last = Some(Instant::now());
        last
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ItadError {
    #[error("IsThereAnyDeal could not be reached: {0}")]
    Network(reqwest::Error),
    #[error("IsThereAnyDeal answered {0}")]
    Status(StatusCode),
    #[error("IsThereAnyDeal sent something unexpected")]
    Unexpected,
}

impl From<reqwest::Error> for ItadError {
    fn from(error: reqwest::Error) -> Self {
        Self::Network(error.without_url())
    }
}

#[derive(Debug, Deserialize)]
struct LookupResponse {
    found: bool,
    game: Option<Game>,
}

#[derive(Debug, Deserialize)]
struct Game {
    id: String,
    slug: String,
    title: String,
}

#[derive(Debug, Deserialize)]
struct Shop {
    id: u32,
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Price {
    amount_int: u32,
    currency: String,
}

#[derive(Debug, Deserialize)]
struct Deal {
    price: Price,
    regular: Price,
    cut: f64,
}

#[derive(Debug, Deserialize)]
struct HistoryEntry {
    timestamp: String,
    shop: Shop,
    deal: Option<Deal>,
}

#[derive(Debug, Deserialize)]
struct LowRecord {
    low: Option<Low>,
}

#[derive(Debug, Deserialize)]
struct Low {
    shop: Shop,
    price: Price,
    regular: Price,
    cut: f64,
    timestamp: String,
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("Patina")
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("a client with static settings builds")
}

fn point(
    timestamp: &str,
    shop: Shop,
    price: Price,
    regular: Price,
    cut: f64,
) -> Option<PricePoint> {
    Some(PricePoint {
        timestamp: parse_iso_datetime(timestamp)?,
        shop_id: shop.id,
        shop_name: shop.name,
        price_cents: price.amount_int,
        regular_cents: regular.amount_int,
        currency: price.currency,
        // The spec bounds it to 0 to 100.
        cut: cut.clamp(0.0, 100.0).round() as u8,
    })
}

/// A slug safe to put in a link: letters, digits and dashes.
fn is_safe_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= MAX_SLUG_CHARS
        && slug
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
}

fn parse_lookup(body: &[u8]) -> Result<Option<Game>, ItadError> {
    let lookup: LookupResponse = serde_json::from_slice(body).map_err(|_| ItadError::Unexpected)?;
    Ok(lookup.game.filter(|_| lookup.found))
}

fn parse_history(body: &[u8]) -> Result<Vec<PricePoint>, ItadError> {
    let entries: Vec<HistoryEntry> =
        serde_json::from_slice(body).map_err(|_| ItadError::Unexpected)?;
    let mut points: Vec<PricePoint> = entries
        .into_iter()
        .filter_map(|entry| {
            let deal = entry.deal?;
            point(
                &entry.timestamp,
                entry.shop,
                deal.price,
                deal.regular,
                deal.cut,
            )
        })
        .collect();
    points.sort_by_key(|point| std::cmp::Reverse(point.timestamp));
    points.truncate(MAX_POINTS);
    Ok(points)
}

fn parse_low(body: &[u8]) -> Result<Option<PricePoint>, ItadError> {
    let records: Vec<LowRecord> =
        serde_json::from_slice(body).map_err(|_| ItadError::Unexpected)?;
    Ok(records
        .into_iter()
        .find_map(|record| record.low)
        .and_then(|low| point(&low.timestamp, low.shop, low.price, low.regular, low.cut)))
}

async fn read_capped(response: reqwest::Response) -> Result<Vec<u8>, ItadError> {
    use futures_util::StreamExt;

    let status = response.status();
    if !status.is_success() {
        return Err(ItadError::Status(status));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES as u64)
    {
        return Err(ItadError::Unexpected);
    }
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if body.len() + chunk.len() > MAX_BODY_BYTES {
            return Err(ItadError::Unexpected);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn endpoint(config: &ItadConfig, path: &str) -> Result<Url, ItadError> {
    Url::parse(&format!("{}{path}", config.api_url)).map_err(|_| ItadError::Unexpected)
}

/// An ISO 8601 date-time `days` ago, for the history's `since`.
fn days_ago(now: i64, days: i64) -> String {
    let since = now - days * SECONDS_PER_DAY;
    let (year, month, day) = patina_core::dates::civil_from_unix(since);
    format!("{year:04}-{month:02}-{day:02}T00:00:00Z")
}

/// Looks a well-known game up, to test the key.
pub async fn check(config: &ItadConfig) -> Result<(), ItadError> {
    /// Portal.
    const APP_ID: &str = "400";
    let mut lookup = endpoint(config, "/games/lookup/v1")?;
    lookup.query_pairs_mut().append_pair("appid", APP_ID);
    let response = http()
        .get(lookup)
        .header(KEY_HEADER, config.api_key.expose())
        .send()
        .await?;
    parse_lookup(&read_capped(response).await?)?;
    Ok(())
}

/// The game's prices: a lookup, its history and its lowest price.
pub async fn price_history(
    config: &ItadConfig,
    throttle: &Throttle,
    query: &PriceQuery,
    now: i64,
) -> Result<PriceHistory, ItadError> {
    let client = http();
    let key = config.api_key.expose();

    let mut lookup = endpoint(config, "/games/lookup/v1")?;
    match (query.steam_app_id, query.title.as_deref()) {
        (Some(app_id), _) => lookup
            .query_pairs_mut()
            .append_pair("appid", &app_id.to_string()),
        (None, title) => lookup
            .query_pairs_mut()
            .append_pair("title", title.unwrap_or_default().trim()),
    };
    let body = {
        let _turn = throttle.turn().await;
        read_capped(client.get(lookup).header(KEY_HEADER, key).send().await?).await?
    };
    let Some(game) = parse_lookup(&body)? else {
        return Ok(PriceHistory::NotFound);
    };
    if !is_safe_slug(&game.slug) || uuid::Uuid::try_parse(&game.id).is_err() {
        return Err(ItadError::Unexpected);
    }

    let mut history = endpoint(config, "/games/history/v2")?;
    history
        .query_pairs_mut()
        .append_pair("id", &game.id)
        .append_pair("country", &query.country)
        .append_pair("since", &days_ago(now, HISTORY_DAYS));
    let body = {
        let _turn = throttle.turn().await;
        read_capped(client.get(history).header(KEY_HEADER, key).send().await?).await?
    };
    let points = parse_history(&body)?;

    let mut low = endpoint(config, "/games/historylow/v1")?;
    low.query_pairs_mut().append_pair("country", &query.country);
    let body = {
        let _turn = throttle.turn().await;
        read_capped(
            client
                .post(low)
                .header(KEY_HEADER, key)
                .json(&[&game.id])
                .send()
                .await?,
        )
        .await?
    };
    let lowest = parse_low(&body)?;

    Ok(PriceHistory::Found {
        title: game.title,
        page_url: format!("{PAGE_URL}/{}/", game.slug),
        history: points,
        lowest,
        fetched_at: now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_documented_examples() {
        let found = br#"{"found":true,"game":{"id":"018d937f-07fc-72ed-8517-d8e24cb1eb22",
            "slug":"europa-universalis-iv","title":"Europa Universalis IV","type":"game",
            "mature":false,"assets":{}}}"#;
        let game = parse_lookup(found).unwrap().unwrap();
        assert_eq!(game.slug, "europa-universalis-iv");
        assert!(parse_lookup(br#"{"found":false}"#).unwrap().is_none());

        let history = br#"[
          {"timestamp":"2022-12-14T00:12:29+01:00","shop":{"id":61,"name":"Steam"},
           "deal":{"price":{"amount":39.99,"amountInt":3999,"currency":"EUR"},
                   "regular":{"amount":39.99,"amountInt":3999,"currency":"EUR"},"cut":0}},
          {"timestamp":"2022-12-27T11:21:08+01:00","shop":{"id":61,"name":"Steam"},
           "deal":{"price":{"amount":9.99,"amountInt":999,"currency":"EUR"},
                   "regular":{"amount":39.99,"amountInt":3999,"currency":"EUR"},"cut":75}},
          {"timestamp":"2022-12-01T00:00:00+00:00","shop":{"id":61,"name":"Steam"},"deal":null}
        ]"#;
        let points = parse_history(history).unwrap();
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].price_cents, 999, "newest first");
        assert_eq!(points[0].cut, 75);
        assert_eq!(points[0].timestamp, 1_672_136_468);

        let low = br#"[{"id":"01849782-1017-7389-8de4-c97c587fd7e3","low":{
            "shop":{"id":47,"name":"MacGameStore"},
            "price":{"amount":3.99,"amountInt":399,"currency":"USD"},
            "regular":{"amount":21.99,"amountInt":2199,"currency":"USD"},
            "cut":82,"timestamp":"2022-11-27T21:33:36+01:00"}}]"#;
        let lowest = parse_low(low).unwrap().unwrap();
        assert_eq!(
            (lowest.price_cents, lowest.shop_name.as_str()),
            (399, "MacGameStore")
        );
        assert!(parse_history(b"not json").is_err());
    }

    #[test]
    fn only_plain_slugs_become_links() {
        assert!(is_safe_slug("red-dead-redemption-2"));
        assert!(!is_safe_slug("../admin"));
        assert!(!is_safe_slug("a/b"));
        assert!(!is_safe_slug(""));
    }

    #[test]
    fn asks_for_two_years_of_history() {
        assert_eq!(days_ago(1_767_225_600, 0), "2026-01-01T00:00:00Z");
        assert_eq!(days_ago(1_767_225_600, 1), "2025-12-31T00:00:00Z");
    }
}
