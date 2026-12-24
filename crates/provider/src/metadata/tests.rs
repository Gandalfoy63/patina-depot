//! End-to-end checks: real router and database, and a Steam made of its own
//! captured answers.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use axum::Router;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{Method, Request, StatusCode, header};
use axum::routing::get;
use patina_core::api::AccessMode;
use serde_json::{Value, json};

use super::*;
use crate::api_tests::{Depot, admin_request, body, new_key};
use crate::metadata::steam::tests::{ITEMS, PAGE_ENGLISH, PAGE_FRENCH};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";
const HADES: u64 = 1_145_360;
const EVIL_2005: u64 = 254_700;

#[derive(Default)]
struct Steam {
    is_down: AtomicBool,
    /// What IGDB answers with; 0 stands for its sample games.
    igdb_status: std::sync::atomic::AtomicU16,
    asked: AtomicUsize,
}

type Service = State<Arc<Steam>>;
type Asked = Query<HashMap<String, String>>;
type Answer = Result<axum::Json<Value>, StatusCode>;

impl Steam {
    fn answer(&self, value: Value) -> Answer {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.is_down.load(Ordering::SeqCst) {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        Ok(axum::Json(value))
    }
}

fn listed() -> Vec<Value> {
    let items: Value = serde_json::from_str(ITEMS).unwrap();
    items["response"]["store_items"].as_array().unwrap().clone()
}

async fn fake_steam(steam: Arc<Steam>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let search = async |State(steam): Service, Query(query): Asked| {
        let term = query["term"].to_lowercase();
        let hits: Vec<Value> = listed()
            .iter()
            .filter(|item| {
                item["name"]
                    .as_str()
                    .unwrap()
                    .to_lowercase()
                    .contains(&term)
            })
            .map(|item| json!({ "type": "app", "name": item["name"], "id": item["appid"] }))
            .collect();
        steam.answer(json!({ "total": hits.len(), "items": hits }))
    };
    let items = async |State(steam): Service, Query(query): Asked| {
        let input: Value = serde_json::from_str(&query["input_json"]).unwrap();
        let ids = input["ids"].as_array().unwrap();
        let mut found = listed();
        found.retain(|item| ids.iter().any(|id| id["appid"] == item["appid"]));
        steam.answer(json!({ "response": { "store_items": found } }))
    };
    let page = async |State(steam): Service, Query(query): Asked| {
        let id = &query["appids"];
        let is_french = query["l"] == "french";
        let answer = if *id == HADES.to_string() {
            serde_json::from_str(if is_french { PAGE_FRENCH } else { PAGE_ENGLISH }).unwrap()
        } else {
            let text = format!("{} {id}", if is_french { "Jeu" } else { "Game" });
            json!({ id: { "success": true, "data": { "short_description": text, "ratings": [] } } })
        };
        steam.answer(answer)
    };
    let igdb = async |State(steam): Service| match steam.igdb_status.load(Ordering::SeqCst) {
        0 => Ok(crate::metadata::igdb::tests::GAMES),
        status => Err(StatusCode::from_u16(status).unwrap()),
    };
    let token = async || axum::Json(json!({ "access_token": "fake", "expires_in": 3600 }));
    let app = Router::new()
        .route("/token", axum::routing::post(token))
        .route("/games", axum::routing::post(igdb))
        .route("/api/storesearch/", get(search))
        .route("/IStoreBrowseService/GetItems/v1", get(items))
        .route("/api/appdetails", get(page))
        .route(
            "/store_item_assets/{*path}",
            get(
                async |axum::extract::Path(path): axum::extract::Path<String>| {
                    if path.ends_with("logo.png") {
                        // A page in place of a picture.
                        return b"<html>".as_slice();
                    }
                    PNG
                },
            ),
        )
        .with_state(steam);
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

async fn depot() -> (Depot, (String, String), Arc<Steam>) {
    let steam = Arc::new(Steam::default());
    let mut depot = Depot::new(AccessMode::Lan).await;
    let mut config = depot.state.config.clone();
    config.sources.test_url = Some(fake_steam(steam.clone()).await);
    depot.state = AppState::new(depot.state.pool.clone(), config, AccessMode::Lan, None);
    let depot = depot.with_owner().await;
    let session = depot.sign_in().await;
    (depot, session, steam)
}

/// The same Depot started again with an IGDB key.
fn with_igdb(depot: &mut Depot) {
    let mut config = depot.state.config.clone();
    config.sources.igdb = Some(crate::config::IgdbKeys {
        client_id: "id".to_owned(),
        client_secret: crate::config::Secret::new("fake"),
    });
    depot.state = AppState::new(depot.state.pool.clone(), config, AccessMode::Lan, None);
}

async fn add_game(depot: &Depot, id: &str, title: &str, platform: &str, folder: &str) {
    sqlx::query(
        "INSERT INTO games (id, family_id, title, platform, format, storage_path, folder, source_key,
                            status, match_kind, added_at, updated_at)
         VALUES (?1, 'family-' || ?1, ?2, ?3, 'folder', '/s', ?4, ?1, 'ready', 'manual', 1, 1)",
    )
    .bind(id)
    .bind(title)
    .bind(platform)
    .bind(folder)
    .execute(&depot.state.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO game_files (game_id, path, size_bytes, modified_at, blake3) VALUES (?, 'a.exe', 10, 1, 'aa')",
    )
    .bind(id)
    .execute(&depot.state.pool)
    .await
    .unwrap();
}

async fn read(depot: &Depot, session: &(String, String), id: &str) -> AdminGameMetadata {
    let uri = format!("/api/v1/admin/games/{id}/metadata");
    let request = admin_request(Method::GET, &uri, session, None);
    body(depot.send(request).await).await
}

async fn change(
    depot: &Depot,
    session: &(String, String),
    id: &str,
    value: Value,
) -> AdminGameMetadata {
    let uri = format!("/api/v1/admin/games/{id}/metadata");
    let answer = depot
        .send(admin_request(Method::PUT, &uri, session, Some(&value)))
        .await;
    assert_eq!(answer.status(), StatusCode::OK);
    body(answer).await
}

fn with_key(uri: &str, key: &str) -> Request<Body> {
    Request::get(uri)
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn a_known_game_is_described_for_those_who_may_see_it() {
    let (depot, session, steam) = depot().await;
    add_game(&depot, "hades", "Hades", "switch", "switch/nsp/Hades").await;
    assert!(!pass(&depot.state).await);
    let asked = steam.asked.load(Ordering::SeqCst);
    assert!(!pass(&depot.state).await);
    assert_eq!(steam.asked.load(Ordering::SeqCst), asked, "nothing is due");

    let known = read(&depot, &session, "hades").await;
    assert_eq!(known.state, MetadataState::Recognised);
    assert_eq!(known.shown.ids[0].id, HADES);
    assert!(known.art.has_cover && known.art.has_hero && !known.art.has_logo);
    assert_eq!(known.next_try_at, None);

    let sam = new_key(&depot, &session, "sam").await.secret;
    let alex = new_key(&depot, &session, "alex").await.secret;
    sqlx::query("UPDATE users SET can_see_all_games = 0 WHERE username = 'alex'")
        .execute(&depot.state.pool)
        .await
        .unwrap();
    let uri = "/api/v1/games/family-hades/metadata";
    let shown: DepotGameMetadata = body(depot.send(with_key(uri, &sam)).await).await;
    assert_eq!(shown.details, known.shown);
    assert!(shown.details.description.fr.unwrap().starts_with("Défiez"));
    for (request, expected) in [
        (with_key(uri, &alex), StatusCode::NOT_FOUND),
        (
            Request::get(uri).body(Body::empty()).unwrap(),
            StatusCode::UNAUTHORIZED,
        ),
        (
            with_key("/api/v1/games/family-hades/art/cover", &sam),
            StatusCode::OK,
        ),
        (
            with_key("/api/v1/admin/metadata", &sam),
            StatusCode::UNAUTHORIZED,
        ),
    ] {
        assert_eq!(depot.send(request).await.status(), expected);
    }
}

#[tokio::test]
async fn a_remake_waits_for_the_owner_and_their_choice_stays() {
    let (depot, session, _steam) = depot().await;
    add_game(
        &depot,
        "evil",
        "Resident Evil 4",
        "pc",
        "pc/gog/Resident Evil 4",
    )
    .await;
    add_game(
        &depot,
        "dated",
        "Resident Evil 4",
        "pc",
        "pc/gog/Resident Evil 4 (2005)",
    )
    .await;
    // Pictures an earlier version found by name alone.
    sqlx::query("INSERT INTO game_art (family_id, title, cover, looked_up_at) VALUES ('family-evil', 'Resident Evil 4', 'cover.png', 1)")
        .execute(&depot.state.pool)
        .await
        .unwrap();
    pass(&depot.state).await;

    let dated = read(&depot, &session, "dated").await;
    assert_eq!(dated.shown.ids[0].id, EVIL_2005, "its folder has the year");
    let unknown = read(&depot, &session, "evil").await;
    assert_eq!(unknown.state, MetadataState::Unrecognised);
    assert!(unknown.found.is_none() && !unknown.art.has_cover);
    let same: Vec<_> = unknown
        .matches
        .iter()
        .filter(|found| found.is_same_name)
        .map(|found| found.release_year)
        .collect();
    assert_eq!(same, [Some(2023), Some(2005)]);
    let request = admin_request(Method::GET, "/api/v1/admin/metadata", &session, None);
    let status: MetadataStatus = body(depot.send(request).await).await;
    assert_eq!((status.games, status.described), (2, 1));
    assert_eq!((status.unrecognised, status.with_pictures), (1, 1));
    assert_eq!(status.unrecognised_games[0].id, "evil");
    assert!(!status.is_running && status.finished_at.is_some());

    let choice = json!({
        "choice": { "kind": "match", "service": "steam", "id": EVIL_2005, "title": "Resident Evil 4 (2005)" },
        "own": { "title": "Biohazard 4", "description": { "fr": "Le mien" } },
    });
    let chosen = change(&depot, &session, "evil", choice).await;
    assert!(chosen.is_chosen && chosen.art.has_cover);
    assert_eq!(chosen.state, MetadataState::Recognised);
    assert_eq!(chosen.matches.len(), unknown.matches.len());

    ask_scan(&depot.state, true).await.unwrap();
    pass(&depot.state).await;
    let after = read(&depot, &session, "evil").await;
    assert!(after.is_chosen && after.art.has_cover);
    assert_eq!(after.shown.title.as_deref(), Some("Biohazard 4"));
    assert_eq!(after.shown.description.fr.as_deref(), Some("Le mien"));
    assert_eq!(after.shown.description.en.as_deref(), Some("Game 254700"));
    let found = after.found.unwrap();
    assert_eq!(found.description.fr.as_deref(), Some("Jeu 254700"));

    // None is right: no data, and no more lookups.
    let nothing = json!({ "choice": { "kind": "nothing" }, "own": {} });
    let nothing = change(&depot, &session, "evil", nothing).await;
    assert!(nothing.found.is_none() && !nothing.art.has_cover);
    assert_eq!(nothing.shown, GameDetails::default());
    ask_scan(&depot.state, true).await.unwrap();
    pass(&depot.state).await;
    assert!(read(&depot, &session, "evil").await.found.is_none());
    let status = super::status(&depot.state).await.unwrap();
    assert_eq!(status.unrecognised, 0, "the owner answered");

    let automatic = json!({ "choice": { "kind": "automatic" } });
    let automatic = change(&depot, &session, "evil", automatic).await;
    assert!(!automatic.is_chosen);
    assert_eq!(automatic.state, MetadataState::Unrecognised);
    let folder = crate::recognise::art_folder(&depot.state.config.data_dir, "family-evil").unwrap();
    assert_eq!(std::fs::read_dir(folder).unwrap().count(), 0);
}

#[tokio::test]
async fn a_service_that_is_away_is_asked_again_and_takes_nothing_away() {
    let (depot, session, steam) = depot().await;
    add_game(&depot, "hades", "Hades", "pc", "pc/gog/Hades").await;
    pass(&depot.state).await;
    steam.is_down.store(true, Ordering::SeqCst);
    for number in 0..5 {
        let id = format!("new{number}");
        add_game(&depot, &id, "Hades II", "pc", &id).await;
    }
    ask_scan(&depot.state, true).await.unwrap();
    assert!(pass(&depot.state).await, "it pauses");
    let status = super::status(&depot.state).await.unwrap();
    assert_eq!(status.failed, FAILURES_BEFORE_PAUSE);
    assert_eq!(status.described, 1);
    let waits = read(&depot, &session, "new0").await;
    assert_eq!(waits.state, MetadataState::Failed);
    assert!(waits.next_try_at > Some(now_seconds()));

    steam.is_down.store(false, Ordering::SeqCst);
    ask_scan(&depot.state, false).await.unwrap();
    pass(&depot.state).await;
    let status = super::status(&depot.state).await.unwrap();
    assert_eq!((status.failed, status.described), (0, 6));

    // A failure after that keeps what is shown.
    steam.is_down.store(true, Ordering::SeqCst);
    ask_scan(&depot.state, true).await.unwrap();
    pass(&depot.state).await;
    let status = super::status(&depot.state).await.unwrap();
    assert_eq!((status.failed, status.described), (0, 6));
}

#[tokio::test]
async fn only_the_owner_changes_metadata() {
    let (depot, session, _steam) = depot().await;
    add_game(&depot, "hades", "Hades", "pc", "pc/gog/Hades").await;
    let uri = "/api/v1/admin/games/hades/metadata";
    let nobody = (String::new(), session.1.clone());
    let no_csrf = (session.0.clone(), String::new());
    let empty = json!({});
    for (request, expected) in [
        (
            admin_request(Method::GET, uri, &nobody, None),
            StatusCode::UNAUTHORIZED,
        ),
        (
            admin_request(Method::PUT, uri, &no_csrf, Some(&empty)),
            StatusCode::FORBIDDEN,
        ),
        (
            admin_request(
                Method::POST,
                "/api/v1/admin/metadata/scan",
                &no_csrf,
                Some(&empty),
            ),
            StatusCode::FORBIDDEN,
        ),
        (
            admin_request(
                Method::POST,
                "/api/v1/admin/metadata/scan",
                &session,
                Some(&json!({ "is_whole": true })),
            ),
            StatusCode::ACCEPTED,
        ),
        (
            admin_request(
                Method::GET,
                "/api/v1/admin/games/nope/metadata",
                &session,
                None,
            ),
            StatusCode::NOT_FOUND,
        ),
        (
            admin_request(
                Method::PUT,
                uri,
                &session,
                Some(&json!({ "own": { "release_date": "2020-02-30" } })),
            ),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            admin_request(
                Method::PUT,
                uri,
                &session,
                Some(
                    &json!({ "choice": { "kind": "match", "service": "igdb", "id": 1, "title": "x" } }),
                ),
            ),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        assert_eq!(depot.send(request).await.status(), expected);
    }
    let search = format!("{uri}?search=resident%20evil");
    let request = admin_request(Method::GET, &search, &session, None);
    let found: AdminGameMetadata = body(depot.send(request).await).await;
    assert_eq!(found.matches.len(), 2);
}

#[test]
fn texts_lose_their_tags_and_entities() {
    assert_eq!(
        clean_text("Tom &amp; Jerry&#39;s <b>big</b><br>day &lt;3 &bogus; 1 < 2 & é"),
        "Tom & Jerry's big day <3 &bogus; 1 < 2 & é"
    );
    assert_eq!(age_rating("USK", "USK_16").unwrap().rating, "16");
    assert_eq!(age_rating("ESRB", "e10").unwrap().rating, "E10+");
    assert!(age_rating("ESRB", "RP").is_none());
}

#[test]
fn waits_grow_up_to_a_day() {
    assert_eq!(retry_at(0, 0), 300);
    assert_eq!(retry_at(0, 1), 600);
    assert_eq!(retry_at(0, 40), DAY);
}

#[tokio::test]
async fn a_refused_key_is_said_and_takes_nothing_away() {
    let (mut depot, session, steam) = depot().await;
    with_igdb(&mut depot);
    steam.igdb_status.store(401, Ordering::SeqCst);
    let folder = "gc/iso/Resident Evil 4";
    add_game(&depot, "evil", "Resident Evil 4", "gc", folder).await;
    sqlx::query("INSERT INTO game_art (family_id, title, cover, looked_up_at) VALUES ('family-evil', 'Resident Evil 4', 'cover.png', 1)")
        .execute(&depot.state.pool)
        .await
        .unwrap();
    assert!(!pass(&depot.state).await, "a refusal is not an outage");
    let status = super::status(&depot.state).await.unwrap();
    assert_eq!(status.refused, [MetadataService::Igdb]);
    assert_eq!((status.failed, status.unrecognised), (1, 0));
    assert!(read(&depot, &session, "evil").await.art.has_cover);

    // The key is corrected, which starts the Depot again.
    steam.igdb_status.store(0, Ordering::SeqCst);
    with_igdb(&mut depot);
    pass(&depot.state).await;
    let status = super::status(&depot.state).await.unwrap();
    assert!(status.refused.is_empty());
    assert_eq!((status.looked_up, status.to_look_up), (0, 1));
    let known = read(&depot, &session, "evil").await;
    assert_ne!(known.state, MetadataState::Failed, "it was asked again");
}

#[tokio::test]
async fn steam_still_answers_for_its_own_games_while_igdb_is_away() {
    let (mut depot, _session, steam) = depot().await;
    with_igdb(&mut depot);
    steam.igdb_status.store(503, Ordering::SeqCst);
    let mut wanted = names::Wanted {
        title: "Hades".to_owned(),
        platform: Platform::Pc,
        year: None,
        steam_app: Some(u32::try_from(HADES).unwrap()),
    };
    let answered = lookup::look_up(&depot.state, &wanted).await.unwrap();
    let found = answered.found.unwrap();
    assert_eq!(found.details.ids[0].id, HADES);
    assert!(found.is_incomplete && answered.is_well_known);
    // A name alone waits for IGDB, which may know two games of it.
    wanted.steam_app = None;
    assert!(lookup::look_up(&depot.state, &wanted).await.is_err());
}

#[tokio::test]
async fn the_owner_does_not_wait_for_a_pause_to_end() {
    let (depot, _session, steam) = depot().await;
    steam.is_down.store(true, Ordering::SeqCst);
    for number in 0..4 {
        let id = format!("new{number}");
        add_game(&depot, &id, "Hades", "pc", &id).await;
    }
    let worker = tokio::spawn(run(depot.state.clone()));
    let until = async |is_done: &dyn Fn(&MetadataStatus) -> bool| {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let status = super::status(&depot.state).await.unwrap();
                if is_done(&status) {
                    return status;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap()
    };
    let paused = until(&|status| status.paused_until.is_some()).await;
    assert!(paused.paused_until > Some(now_seconds()));
    assert_eq!(paused.to_look_up, 4);
    steam.is_down.store(false, Ordering::SeqCst);
    // New games alone do not end the pause.
    depot.state.metadata.wake();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let status = super::status(&depot.state).await.unwrap();
    assert!(status.paused_until.is_some());
    ask_scan(&depot.state, false).await.unwrap();
    let done = until(&|status| status.described == 4).await;
    assert!(!done.is_requested && done.paused_until.is_none());
    worker.abort();
}
