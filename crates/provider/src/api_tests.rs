//! End-to-end checks of the API: real router, real SQLite, no network.

use std::net::SocketAddr;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Method, Request, Response, StatusCode, header};
use patina_core::api::{
    AccessMode, AdminSession, ApiErrorBody, ApiErrorCode, CreatedKey, DepotUser, MeResponse,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::auth::{self, SESSION_COOKIE, password};
use crate::config::{Config, TlsSource};
use crate::db;
use crate::server::router;
use crate::state::AppState;

const MAX_TEST_BODY_BYTES: usize = 1024 * 1024;
pub(crate) const OWNER_PASSWORD: &str = "a long test password";
const FINGERPRINT: &str = "ab12";
const LAN_PEER: &str = "192.168.1.20:50000";

pub(crate) struct Depot {
    pub state: AppState,
    peer: SocketAddr,
    /// The Depot's data folder, removed with the test.
    _data: tempfile::TempDir,
}

impl Depot {
    pub async fn new(mode: AccessMode) -> Self {
        Self::with_storage(mode, Vec::new()).await
    }

    async fn with_storage(mode: AccessMode, storage_paths: Vec<std::path::PathBuf>) -> Self {
        Self::build(mode, storage_paths, None).await
    }

    async fn build(
        mode: AccessMode,
        storage_paths: Vec<std::path::PathBuf>,
        discord: Option<crate::config::DiscordConfig>,
    ) -> Self {
        let pool = db::test_pool().await;
        let data = tempfile::tempdir().unwrap();
        let config = Config {
            bind_addr: "127.0.0.1:8787".parse().unwrap(),
            log_filter: "info".to_owned(),
            data_dir: data.path().to_path_buf(),
            storage_paths,
            public_url: Some("https://depot.test:8787".to_owned()),
            tls: TlsSource::SelfSigned,
            admin_dir: None,
            backup: None,
            import: None,
            acquisition: None,
            discord,
            discord_bot_token: None,
            shared_upload_bytes: None,
            screenscraper: None,
            wake_on_lan: None,
            itad: None,
            sources: crate::config::SourcesConfig::default(),
        };
        Self {
            state: AppState::new(pool, config, mode, Some(FINGERPRINT.to_owned())),
            peer: LAN_PEER.parse().unwrap(),
            _data: data,
        }
    }

    fn from(mut self, peer: &str) -> Self {
        self.peer = peer.parse().unwrap();
        self
    }

    fn app(&self) -> Router {
        router(self.state.clone()).layer(MockConnectInfo(self.peer))
    }

    pub async fn send(&self, request: Request<Body>) -> Response<Body> {
        self.app().oneshot(request).await.expect("router responds")
    }

    pub async fn with_owner(self) -> Self {
        let hash = password::hash_password(OWNER_PASSWORD).unwrap();
        auth::set_owner(&self.state.pool, "owner", &hash)
            .await
            .unwrap();
        self
    }

    /// Signs in and returns the cookie header value and the CSRF token.
    pub async fn sign_in(&self) -> (String, String) {
        let response = self
            .send(json_request(
                Method::POST,
                "/api/v1/admin/session",
                &json!({ "username": "Owner", "password": OWNER_PASSWORD }),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        let set_cookie = response
            .headers()
            .get(header::SET_COOKIE)
            .expect("a session cookie")
            .to_str()
            .unwrap()
            .to_owned();
        let session: AdminSession = body(response).await;
        let cookie = set_cookie.split(';').next().unwrap().to_owned();
        (cookie, session.csrf_token)
    }
}

pub(crate) fn json_request(method: Method, uri: &str, value: &Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(value.to_string()))
        .unwrap()
}

pub(crate) fn admin_request(
    method: Method,
    uri: &str,
    session: &(String, String),
    value: Option<&Value>,
) -> Request<Body> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, &session.0)
        .header(auth::CSRF_HEADER, &session.1)
        .header(header::CONTENT_TYPE, "application/json");
    builder
        .body(value.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .unwrap()
}

fn client_request(uri: &str, key: &str) -> Request<Body> {
    Request::get(uri)
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .body(Body::empty())
        .unwrap()
}

pub(crate) async fn body<T: DeserializeOwned>(response: Response<Body>) -> T {
    let bytes = to_bytes(response.into_body(), MAX_TEST_BODY_BYTES)
        .await
        .expect("body reads");
    serde_json::from_slice(&bytes).expect("body is the expected JSON")
}

pub(crate) async fn error_code(response: Response<Body>) -> ApiErrorCode {
    body::<ApiErrorBody>(response).await.code
}

/// Creates a user and a key for them; returns the key's secret.
pub(crate) async fn new_key(
    depot: &Depot,
    session: &(String, String),
    username: &str,
) -> CreatedKey {
    let response = depot
        .send(admin_request(
            Method::POST,
            "/api/v1/admin/users",
            session,
            Some(&json!({ "username": username, "display_name": "Sam" })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let user: DepotUser = body(response).await;
    let response = depot
        .send(admin_request(
            Method::POST,
            &format!("/api/v1/admin/users/{}/keys", user.id),
            session,
            Some(&json!({ "label": "Steam Deck" })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    body(response).await
}

#[tokio::test]
async fn unknown_paths_get_a_json_404() {
    let depot = Depot::new(AccessMode::Lan).await;
    let response = depot
        .send(
            Request::get("/api/v1/does-not-exist")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(error_code(response).await, ApiErrorCode::NotFound);
}

#[tokio::test]
async fn responses_carry_security_headers() {
    let depot = Depot::new(AccessMode::Lan).await;
    let response = depot
        .send(Request::get("/api/v1/me").body(Body::empty()).unwrap())
        .await;
    let headers = response.headers();
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
    assert!(headers.contains_key(header::CONTENT_SECURITY_POLICY));
}

#[tokio::test]
async fn the_api_needs_a_key() {
    let depot = Depot::new(AccessMode::Lan).await;
    let missing = depot
        .send(Request::get("/api/v1/me").body(Body::empty()).unwrap())
        .await;
    assert_eq!(missing.status(), StatusCode::UNAUTHORIZED);

    let unknown = depot
        .send(client_request(
            "/api/v1/me",
            &uuid::Uuid::new_v4().to_string(),
        ))
        .await;
    assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(error_code(unknown).await, ApiErrorCode::Unauthorized);
}

#[tokio::test]
async fn a_new_key_works_until_it_is_revoked() {
    let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
    let session = depot.sign_in().await;
    let created = new_key(&depot, &session, "sam").await;

    assert!(
        created
            .link
            .starts_with("patina://depot/link?url=https%3A%2F%2Fdepot.test%3A8787&key=")
    );
    assert!(
        created
            .link
            .ends_with(&format!("&fingerprint={FINGERPRINT}"))
    );
    let stored: String = sqlx::query_scalar("SELECT key_hash FROM client_keys")
        .fetch_one(&depot.state.pool)
        .await
        .unwrap();
    assert_ne!(stored, created.secret, "only the hash is stored");
    assert_eq!(stored, auth::secrets::sha256_hex(&created.secret));

    let response = depot
        .send(client_request("/api/v1/me", &created.secret))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let me: MeResponse = body(response).await;
    assert_eq!(me.username, "sam");
    assert_eq!(me.display_name, "Sam");

    let revoke = depot
        .send(admin_request(
            Method::DELETE,
            &format!("/api/v1/admin/keys/{}", created.key.id),
            &session,
            None,
        ))
        .await;
    assert_eq!(revoke.status(), StatusCode::NO_CONTENT);
    let after = depot
        .send(client_request("/api/v1/me", &created.secret))
        .await;
    assert_eq!(after.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_disabled_user_loses_access() {
    let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
    let session = depot.sign_in().await;
    let created = new_key(&depot, &session, "sam").await;
    let users: Vec<DepotUser> = body(
        depot
            .send(admin_request(
                Method::GET,
                "/api/v1/admin/users",
                &session,
                None,
            ))
            .await,
    )
    .await;
    let response = depot
        .send(admin_request(
            Method::PATCH,
            &format!("/api/v1/admin/users/{}", users[0].id),
            &session,
            Some(&json!({ "is_disabled": true })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let after = depot
        .send(client_request("/api/v1/me", &created.secret))
        .await;
    assert_eq!(after.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn repeated_bad_keys_are_locked_out() {
    let depot = Depot::new(AccessMode::Public)
        .await
        .from("203.0.113.9:4000");
    let policy = auth::limiter::CLIENT_KEYS_PUBLIC;
    for _ in 0..policy.max_failures {
        let response = depot
            .send(client_request(
                "/api/v1/me",
                &uuid::Uuid::new_v4().to_string(),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let locked = depot
        .send(client_request(
            "/api/v1/me",
            &uuid::Uuid::new_v4().to_string(),
        ))
        .await;
    assert_eq!(locked.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(locked.headers().contains_key(header::RETRY_AFTER));
    assert_eq!(error_code(locked).await, ApiErrorCode::RateLimited);
}

#[tokio::test]
async fn lan_mode_refuses_internet_addresses() {
    let depot = Depot::new(AccessMode::Lan).await.from("8.8.8.8:4000");
    let response = depot
        .send(Request::get("/api/v1/me").body(Body::empty()).unwrap())
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(error_code(response).await, ApiErrorCode::Forbidden);
}

#[tokio::test]
async fn sign_in_needs_an_owner_and_the_right_password() {
    let depot = Depot::new(AccessMode::Lan).await;
    let no_owner = depot
        .send(json_request(
            Method::POST,
            "/api/v1/admin/session",
            &json!({ "username": "owner", "password": OWNER_PASSWORD }),
        ))
        .await;
    assert_eq!(no_owner.status(), StatusCode::UNAUTHORIZED);

    let depot = depot.with_owner().await;
    for (username, password) in [("owner", "a wrong password!"), ("someone", OWNER_PASSWORD)] {
        let wrong = depot
            .send(json_request(
                Method::POST,
                "/api/v1/admin/session",
                &json!({ "username": username, "password": password }),
            ))
            .await;
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
        assert!(!wrong.headers().contains_key(header::SET_COOKIE));
    }
}

#[tokio::test]
async fn the_session_cookie_is_locked_down() {
    let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
    let response = depot
        .send(json_request(
            Method::POST,
            "/api/v1/admin/session",
            &json!({ "username": "owner", "password": OWNER_PASSWORD }),
        ))
        .await;
    let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.starts_with(&format!("{SESSION_COOKIE}=")));
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("Secure"));
    assert!(cookie.contains("SameSite=Strict"));
    let token = cookie.split(';').next().unwrap().split('=').nth(1).unwrap();
    let stored: String = sqlx::query_scalar("SELECT token_hash FROM admin_sessions")
        .fetch_one(&depot.state.pool)
        .await
        .unwrap();
    assert_eq!(stored, auth::secrets::sha256_hex(token));
}

#[tokio::test]
async fn changes_need_the_csrf_token() {
    let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
    let session = depot.sign_in().await;
    let without = Request::post("/api/v1/admin/users")
        .header(header::COOKIE, &session.0)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "username": "sam", "display_name": "Sam" }).to_string(),
        ))
        .unwrap();
    let response = depot.send(without).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let wrong = (session.0.clone(), "0".repeat(32));
    let response = depot
        .send(admin_request(
            Method::POST,
            "/api/v1/admin/users",
            &wrong,
            Some(&json!({ "username": "sam", "display_name": "Sam" })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // Reads only need the cookie.
    let read = Request::get("/api/v1/admin/users")
        .header(header::COOKIE, &session.0)
        .body(Body::empty())
        .unwrap();
    assert_eq!(depot.send(read).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn admin_endpoints_need_a_session() {
    let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
    let response = depot
        .send(
            Request::get("/api/v1/admin/users")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // A client key is not an admin session.
    let session = depot.sign_in().await;
    let created = new_key(&depot, &session, "sam").await;
    let response = depot
        .send(client_request("/api/v1/admin/users", &created.secret))
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn sign_out_and_expiry_end_the_session() {
    let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
    let session = depot.sign_in().await;
    let response = depot
        .send(admin_request(
            Method::DELETE,
            "/api/v1/admin/session",
            &session,
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let after = depot
        .send(admin_request(
            Method::GET,
            "/api/v1/admin/users",
            &session,
            None,
        ))
        .await;
    assert_eq!(after.status(), StatusCode::UNAUTHORIZED);

    let session = depot.sign_in().await;
    let long_ago = db::now_seconds() - auth::SESSION_IDLE_SECONDS - 1;
    sqlx::query("UPDATE admin_sessions SET last_seen_at = ?")
        .bind(long_ago)
        .execute(&depot.state.pool)
        .await
        .unwrap();
    let expired = depot
        .send(admin_request(
            Method::GET,
            "/api/v1/admin/users",
            &session,
            None,
        ))
        .await;
    assert_eq!(expired.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn resetting_the_owner_signs_everyone_out() {
    let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
    let session = depot.sign_in().await;
    let depot = depot.with_owner().await;
    let after = depot
        .send(admin_request(
            Method::GET,
            "/api/v1/admin/users",
            &session,
            None,
        ))
        .await;
    assert_eq!(after.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn usernames_are_unique_and_validated() {
    let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
    let session = depot.sign_in().await;
    new_key(&depot, &session, "sam").await;
    let taken = depot
        .send(admin_request(
            Method::POST,
            "/api/v1/admin/users",
            &session,
            Some(&json!({ "username": "SAM", "display_name": "Other" })),
        ))
        .await;
    assert_eq!(taken.status(), StatusCode::CONFLICT);

    let invalid = depot
        .send(admin_request(
            Method::POST,
            "/api/v1/admin/users",
            &session,
            Some(&json!({ "username": "../etc", "display_name": "x" })),
        ))
        .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error_code(invalid).await, ApiErrorCode::InvalidInput);
}

#[tokio::test]
async fn settings_apply_on_restart() {
    let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
    let session = depot.sign_in().await;
    let response = depot
        .send(admin_request(
            Method::PUT,
            "/api/v1/admin/settings",
            &session,
            Some(&json!({ "name": "Home Depot", "access_mode": "tailscale" })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let settings: patina_core::api::DepotSettings = body(response).await;
    assert_eq!(settings.access_mode, AccessMode::Tailscale);
    assert_eq!(settings.running_access_mode, AccessMode::Lan);
    assert_eq!(
        db::load_settings(&depot.state.pool).await.unwrap().name,
        "Home Depot"
    );
}

#[tokio::test]
async fn oversized_bodies_are_refused() {
    let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
    let huge = "x".repeat(200 * 1024);
    let response = depot
        .send(json_request(
            Method::POST,
            "/api/v1/admin/session",
            &json!({ "username": "owner", "password": huge }),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

// Library: review, visibility, downloads.

struct Library {
    depot: Depot,
    session: (String, String),
    key: String,
    _storage: tempfile::TempDir,
}

const PC_GAME_EXE: &[u8] = b"MZ patina quest executable";
/// Not a real BIOS: the Depot serves system files without reading them.
const PS2_BIOS_STAND_IN: &[u8] = b"stand-in for a dumped bios";

async fn library() -> Library {
    let storage = tempfile::tempdir().unwrap();
    let write = |path: &str, bytes: &[u8]| {
        let full = storage.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, bytes).unwrap();
    };
    write("pc/native/Patina Quest/Patina Quest.exe", PC_GAME_EXE);
    write("pc/native/Patina Quest/data/level1.pak", &[7_u8; 4096]);
    write("pc/native/Patina Quest/unins000.exe", b"MZ uninstaller");
    write("gba/gba/Homebrew Demo.gba", b"homebrew rom bytes");
    write("ps2/system/bios/scph-test.bin", PS2_BIOS_STAND_IN);
    let depot = Depot::with_storage(AccessMode::Lan, vec![storage.path().to_path_buf()])
        .await
        .with_owner()
        .await;
    let session = depot.sign_in().await;
    let key = new_key(&depot, &session, "sam").await.secret;
    assert!(crate::library::scan(&depot.state).await);
    crate::library::hash_pending(&depot.state).await;
    Library {
        depot,
        session,
        key,
        _storage: storage,
    }
}

impl Library {
    async fn admin_games(&self) -> Vec<patina_core::api::AdminGame> {
        body(
            self.depot
                .send(admin_request(
                    Method::GET,
                    "/api/v1/admin/games",
                    &self.session,
                    None,
                ))
                .await,
        )
        .await
    }

    async fn game_id(&self, title: &str) -> String {
        self.admin_games()
            .await
            .into_iter()
            .find(|game| game.title == title)
            .unwrap_or_else(|| panic!("{title} was scanned"))
            .id
    }

    async fn patch_game(&self, game_id: &str, value: Value) -> Response<Body> {
        self.depot
            .send(admin_request(
                Method::PATCH,
                &format!("/api/v1/admin/games/{game_id}"),
                &self.session,
                Some(&value),
            ))
            .await
    }

    async fn client_games(&self) -> Vec<patina_core::api::DepotGame> {
        body(
            self.depot
                .send(client_request("/api/v1/games", &self.key))
                .await,
        )
        .await
    }

    async fn publish_pc_game(&self) -> String {
        let game_id = self.game_id("Patina Quest").await;
        let response = self
            .patch_game(
                &game_id,
                json!({ "executable": "Patina Quest.exe", "status": "ready" }),
            )
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        game_id
    }
}

fn file_request(game_id: &str, path: &str, key: &str) -> Request<Body> {
    client_request(
        &format!(
            "/api/v1/games/{game_id}/file?path={}",
            crate::validate::percent_encode(path)
        ),
        key,
    )
}

async fn bytes_of(response: Response<Body>) -> Vec<u8> {
    to_bytes(response.into_body(), MAX_TEST_BODY_BYTES)
        .await
        .unwrap()
        .to_vec()
}

#[tokio::test]
async fn scanned_games_wait_for_review() {
    let library = library().await;
    let games = library.admin_games().await;
    assert_eq!(games.len(), 2);
    assert!(
        games
            .iter()
            .all(|game| game.status == patina_core::api::GameStatus::Review)
    );
    assert!(
        games
            .iter()
            .all(|game| game.hashed_count == game.file_count)
    );
    assert!(library.client_games().await.is_empty());
}

#[tokio::test]
async fn a_pc_game_needs_an_executable_before_it_is_ready() {
    let library = library().await;
    let game_id = library.game_id("Patina Quest").await;
    let refused = library
        .patch_game(&game_id, json!({ "status": "ready" }))
        .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let candidates: Vec<patina_core::api::ExecutableCandidate> = body(
        library
            .depot
            .send(admin_request(
                Method::GET,
                &format!("/api/v1/admin/games/{game_id}/executables"),
                &library.session,
                None,
            ))
            .await,
    )
    .await;
    assert_eq!(candidates[0].path, "Patina Quest.exe");

    let outside = library
        .patch_game(
            &game_id,
            json!({ "executable": "../../gba/gba/Homebrew Demo.gba" }),
        )
        .await;
    assert_eq!(outside.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_ready_game_downloads_with_ranges_and_checksums() {
    let library = library().await;
    let game_id = library.publish_pc_game().await;
    let games = library.client_games().await;
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].id, game_id);
    assert_eq!(games[0].file_count, 3);

    let detail: patina_core::api::DepotGameDetail = body(
        library
            .depot
            .send(client_request(
                &format!("/api/v1/games/{game_id}"),
                &library.key,
            ))
            .await,
    )
    .await;
    assert_eq!(
        detail.launch.executable.as_deref(),
        Some("Patina Quest.exe")
    );
    let exe = detail
        .files
        .iter()
        .find(|file| file.path == "Patina Quest.exe")
        .unwrap();
    assert_eq!(exe.blake3, blake3::hash(PC_GAME_EXE).to_hex().to_string());

    let full = library
        .depot
        .send(file_request(&game_id, "Patina Quest.exe", &library.key))
        .await;
    assert_eq!(full.status(), StatusCode::OK);
    assert_eq!(full.headers()["x-patina-blake3"], exe.blake3.as_str());
    assert_eq!(bytes_of(full).await, PC_GAME_EXE);

    let mut ranged = file_request(&game_id, "Patina Quest.exe", &library.key);
    ranged
        .headers_mut()
        .insert(header::RANGE, "bytes=3-8".parse().unwrap());
    let partial = library.depot.send(ranged).await;
    assert_eq!(partial.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(bytes_of(partial).await, &PC_GAME_EXE[3..=8]);

    let nested = library
        .depot
        .send(file_request(&game_id, "data/level1.pak", &library.key))
        .await;
    assert_eq!(nested.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_game_soundtrack_lists_and_streams_its_tracks() {
    let library = library().await;
    let game_id = library.publish_pc_game().await;
    let uri = format!("/api/v1/games/{game_id}/soundtrack");
    let empty: patina_core::soundtrack::DepotSoundtrack =
        body(library.depot.send(client_request(&uri, &library.key)).await).await;
    assert!(empty.tracks.is_empty());

    let storage = library.depot.state.config.storage_paths[0].clone();
    let folder = storage.join("pc/native/Patina Quest/Soundtrack");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("02 - Boss.ogg"), [2_u8; 64]).unwrap();
    std::fs::write(folder.join("01 - Title.ogg"), [1_u8; 32]).unwrap();
    std::fs::write(folder.join("cover.jpg"), [0_u8; 8]).unwrap();
    assert!(crate::library::scan(&library.depot.state).await);
    crate::library::hash_pending(&library.depot.state).await;

    let soundtrack: patina_core::soundtrack::DepotSoundtrack =
        body(library.depot.send(client_request(&uri, &library.key)).await).await;
    let titles: Vec<&str> = soundtrack
        .tracks
        .iter()
        .map(|track| track.title.as_str())
        .collect();
    assert_eq!(titles, ["Title", "Boss"]);
    assert_eq!(soundtrack.tracks[0].path, "Soundtrack/01 - Title.ogg");
    assert_eq!(soundtrack.tracks[0].size_bytes, 32);

    let mut ranged = file_request(&game_id, &soundtrack.tracks[1].path, &library.key);
    ranged
        .headers_mut()
        .insert(header::RANGE, "bytes=0-15".parse().unwrap());
    let partial = library.depot.send(ranged).await;
    assert_eq!(partial.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(bytes_of(partial).await, [2_u8; 16]);

    let without_key = Request::get(&uri).body(Body::empty()).unwrap();
    assert_eq!(
        library.depot.send(without_key).await.status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn only_recorded_files_inside_the_game_are_served() {
    let library = library().await;
    let game_id = library.publish_pc_game().await;
    for path in [
        "../../gba/gba/Homebrew Demo.gba",
        "/etc/passwd",
        "data/../../../gba/gba/Homebrew Demo.gba",
        "missing.exe",
        ".patina/game.json",
    ] {
        let response = library
            .depot
            .send(file_request(&game_id, path, &library.key))
            .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        assert_eq!(error_code(response).await, ApiErrorCode::NotFound);
    }
    let without_key = Request::get(format!(
        "/api/v1/games/{game_id}/file?path=Patina%20Quest.exe"
    ))
    .body(Body::empty())
    .unwrap();
    assert_eq!(
        library.depot.send(without_key).await.status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_user_sees_only_the_games_they_were_given() {
    let library = library().await;
    let quest = library.publish_pc_game().await;
    let demo = library.game_id("Homebrew Demo").await;
    let response = library
        .patch_game(&demo, json!({ "status": "ready" }))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(library.client_games().await.len(), 2);

    let users: Vec<DepotUser> = body(
        library
            .depot
            .send(admin_request(
                Method::GET,
                "/api/v1/admin/users",
                &library.session,
                None,
            ))
            .await,
    )
    .await;
    let response = library
        .depot
        .send(admin_request(
            Method::PUT,
            &format!("/api/v1/admin/users/{}/access", users[0].id),
            &library.session,
            Some(&json!({ "can_see_all_games": false, "game_ids": [demo, "not-a-game"] })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let user: DepotUser = body(response).await;
    assert_eq!(user.game_ids, vec![demo.clone()]);

    let games = library.client_games().await;
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].id, demo);
    for uri in [
        format!("/api/v1/games/{quest}"),
        format!("/api/v1/games/{quest}/soundtrack"),
    ] {
        let response = library.depot.send(client_request(&uri, &library.key)).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
    let hidden = library
        .depot
        .send(file_request(&quest, "Patina Quest.exe", &library.key))
        .await;
    assert_eq!(hidden.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn changed_files_are_hidden_until_hashed_again() {
    let library = library().await;
    let game_id = library.publish_pc_game().await;
    let storage = library.depot.state.config.storage_paths[0].clone();
    std::fs::write(
        storage.join("pc/native/Patina Quest/Patina Quest.exe"),
        b"MZ a patched executable",
    )
    .unwrap();
    // Rescan without hashing: the changed file has no checksum yet.
    let discovery = crate::library::discover::discover(
        &storage,
        &crate::library::discover::DatIndex::default(),
    );
    crate::library::merge(&library.depot.state.pool, &storage, &discovery.games)
        .await
        .unwrap();
    assert!(library.client_games().await.is_empty());
    crate::library::hash_pending(&library.depot.state).await;
    let games = library.client_games().await;
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].id, game_id);
}

#[tokio::test]
async fn setup_reports_reach_the_owner() {
    let library = library().await;
    let game_id = library.publish_pc_game().await;
    let report = json!({ "setup": { "steps": [
        { "kind": "run", "label": "Visual C++ 2022", "path": "data/level1.pak", "arguments": ["/quiet"] },
        { "kind": "winetricks", "verbs": ["d3dx9"] }
    ] } });
    let unsafe_report = json!({ "setup": { "steps": [
        { "kind": "run", "label": "Escape", "path": "../../../bin/sh", "arguments": [] }
    ] } });
    let send = |value: Value| {
        Request::post(format!("/api/v1/games/{game_id}/setup-reports"))
            .header(header::AUTHORIZATION, format!("Bearer {}", library.key))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(value.to_string()))
            .unwrap()
    };
    assert_eq!(
        library.depot.send(send(unsafe_report)).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        library.depot.send(send(report)).await.status(),
        StatusCode::CREATED
    );

    let reports: Vec<patina_core::api::SetupReport> = body(
        library
            .depot
            .send(admin_request(
                Method::GET,
                "/api/v1/admin/setup-reports",
                &library.session,
                None,
            ))
            .await,
    )
    .await;
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].username.as_deref(), Some("sam"));
    let accepted = library
        .depot
        .send(admin_request(
            Method::POST,
            &format!("/api/v1/admin/setup-reports/{}", reports[0].id),
            &library.session,
            None,
        ))
        .await;
    assert_eq!(accepted.status(), StatusCode::NO_CONTENT);
    let detail: patina_core::api::DepotGameDetail = body(
        library
            .depot
            .send(client_request(
                &format!("/api/v1/games/{game_id}"),
                &library.key,
            ))
            .await,
    )
    .await;
    assert_eq!(detail.setup.unwrap().steps.len(), 2);
}

#[tokio::test]
async fn the_dashboard_counts_downloads_and_pending_work() {
    let library = library().await;
    let game_id = library.publish_pc_game().await;
    library
        .depot
        .send(file_request(&game_id, "Patina Quest.exe", &library.key))
        .await;
    let dashboard: patina_core::api::Dashboard = body(
        library
            .depot
            .send(admin_request(
                Method::GET,
                "/api/v1/admin/dashboard",
                &library.session,
                None,
            ))
            .await,
    )
    .await;
    assert_eq!(dashboard.users[0].downloads_30_days, 1);
    assert_eq!(dashboard.users[0].bytes_30_days, PC_GAME_EXE.len() as i64);
    assert_eq!(dashboard.popular[0].game_id, game_id);
    assert_eq!(dashboard.pending.games_to_review, 1);
    assert_eq!(dashboard.pending.games_without_setup, 1);
    assert_eq!(dashboard.game_count, 2);
    assert!(dashboard.library.storage[0].is_available);
}

#[tokio::test]
async fn downloads_are_rate_limited_per_key() {
    let library = library().await;
    let game_id = library.publish_pc_game().await;
    for _ in 0..crate::auth::limiter::DOWNLOADS_PRIVATE {
        library
            .depot
            .state
            .downloads
            .take(1, std::time::Instant::now())
            .ok();
    }
    let limited = library
        .depot
        .send(file_request(&game_id, "Patina Quest.exe", &library.key))
        .await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
}

// Imports: uploads into the inbox, then into the Depot's own library.

struct Imports {
    depot: Depot,
    session: (String, String),
    dir: tempfile::TempDir,
}

const IMPORT_LIMIT_BYTES: u64 = 64 * 1024;

async fn imports() -> Imports {
    let dir = tempfile::tempdir().unwrap();
    let mut depot = Depot::with_storage(
        AccessMode::Lan,
        vec![dir.path().join(crate::imports::LIBRARY_DIR)],
    )
    .await;
    let mut config = depot.state.config.clone();
    config.import = Some(crate::config::ImportConfig {
        dir: dir.path().to_owned(),
        released: dir.path().join(crate::imports::LIBRARY_DIR),
        tools: None,
        finished: None,
        max_bytes: IMPORT_LIMIT_BYTES,
    });
    depot.state = AppState::new(
        depot.state.pool.clone(),
        config,
        AccessMode::Lan,
        Some(FINGERPRINT.to_owned()),
    );
    let depot = depot.with_owner().await;
    let session = depot.sign_in().await;
    Imports {
        depot,
        session,
        dir,
    }
}

fn upload_request(name: &str, session: &(String, String), data: Vec<u8>) -> Request<Body> {
    Request::put(format!("/api/v1/admin/imports/files/{name}"))
        .header(header::COOKIE, &session.0)
        .header(auth::CSRF_HEADER, &session.1)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from(data))
        .unwrap()
}

fn zip_bytes(files: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in files {
        writer
            .start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

impl Imports {
    async fn inbox(&self) -> patina_core::api::ImportInbox {
        body(
            self.depot
                .send(admin_request(
                    Method::GET,
                    "/api/v1/admin/imports",
                    &self.session,
                    None,
                ))
                .await,
        )
        .await
    }

    /// Waits for the background import to leave the importing state.
    async fn settled(&self) -> patina_core::api::ImportInbox {
        for _ in 0..200 {
            let inbox = self.inbox().await;
            let is_busy = inbox
                .items
                .iter()
                .any(|item| item.state == patina_core::api::ImportState::Importing);
            let is_scanning = self
                .depot
                .state
                .library
                .is_scanning
                .load(std::sync::atomic::Ordering::SeqCst);
            if !is_busy && !is_scanning {
                return inbox;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("the import did not finish");
    }
}

#[tokio::test]
async fn an_uploaded_archive_becomes_a_game_to_review() {
    let imports = imports().await;
    let archive = zip_bytes(&[("Patina Quest/quest.exe", PC_GAME_EXE)]);
    let response = imports
        .depot
        .send(upload_request(
            "Patina_Quest.zip",
            &imports.session,
            archive,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let inbox = imports.inbox().await;
    assert!(inbox.is_enabled);
    let [item] = inbox.items.as_slice() else {
        panic!("one item: {inbox:?}")
    };
    assert!(item.is_archive);
    assert_eq!(
        item.guess.platform,
        Some(patina_core::platform::Platform::Pc)
    );

    let response = imports
        .depot
        .send(admin_request(
            Method::POST,
            "/api/v1/admin/imports/files/Patina_Quest.zip/import",
            &imports.session,
            Some(&json!({ "title": "Patina Quest", "platform": "pc", "format": "native" })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert!(imports.settled().await.items.is_empty());

    let games: Vec<patina_core::api::AdminGame> = body(
        imports
            .depot
            .send(admin_request(
                Method::GET,
                "/api/v1/admin/games",
                &imports.session,
                None,
            ))
            .await,
    )
    .await;
    let [game] = games.as_slice() else {
        panic!("one game: {games:?}")
    };
    assert_eq!(game.title, "Patina Quest");
    assert!(
        imports
            .dir
            .path()
            .join("library/pc/native/Patina Quest/quest.exe")
            .is_file()
    );
}

#[tokio::test]
async fn uploads_over_the_limit_or_with_bad_names_are_refused() {
    let imports = imports().await;
    let too_big = vec![0_u8; usize::try_from(IMPORT_LIMIT_BYTES).unwrap() + 1];
    let response = imports
        .depot
        .send(upload_request("big.gba", &imports.session, too_big))
        .await;
    assert_eq!(error_code(response).await, ApiErrorCode::InvalidInput);

    for name in ["..", ".hidden", "a%2Fb", "a%5Cb"] {
        let response = imports
            .depot
            .send(upload_request(name, &imports.session, b"x".to_vec()))
            .await;
        assert_ne!(response.status(), StatusCode::CREATED, "{name}");
    }
    let inbox_entries = std::fs::read_dir(imports.dir.path().join(crate::imports::INBOX_DIR))
        .unwrap()
        .count();
    assert_eq!(inbox_entries, 0, "nothing is left behind");
}

#[tokio::test]
async fn an_archive_that_escapes_fails_without_writing_outside() {
    let imports = imports().await;
    let archive = zip_bytes(&[("../../escaped.txt", b"x")]);
    imports
        .depot
        .send(upload_request("evil.zip", &imports.session, archive))
        .await;
    imports
        .depot
        .send(admin_request(
            Method::POST,
            "/api/v1/admin/imports/files/evil.zip/import",
            &imports.session,
            Some(&json!({ "title": "Evil", "platform": "pc", "format": "native" })),
        ))
        .await;
    let inbox = imports.settled().await;
    let [item] = inbox.items.as_slice() else {
        panic!("one item: {inbox:?}")
    };
    let patina_core::api::ImportState::Failed { reason } = &item.state else {
        panic!("failed: {item:?}")
    };
    assert!(!reason.contains('/'), "no paths in the reason");
    let alerts = crate::health::open_alerts(&imports.depot.state.pool)
        .await
        .unwrap();
    assert!(
        alerts
            .iter()
            .any(|alert| alert.kind == patina_core::api::AlertKind::ImportFailed)
    );
    assert!(!imports.dir.path().join("escaped.txt").exists());
    assert!(
        !imports
            .dir
            .path()
            .parent()
            .unwrap()
            .join("escaped.txt")
            .exists()
    );

    let response = imports
        .depot
        .send(admin_request(
            Method::DELETE,
            "/api/v1/admin/imports/files/evil.zip",
            &imports.session,
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(imports.inbox().await.items.is_empty());
    let alerts = crate::health::open_alerts(&imports.depot.state.pool)
        .await
        .unwrap();
    assert!(alerts.is_empty(), "deleting the item clears its alert");
}

#[tokio::test]
async fn imports_need_a_session_and_the_csrf_token() {
    let imports = imports().await;
    let response = imports
        .depot
        .send(
            Request::put("/api/v1/admin/imports/files/a.gba")
                .body(Body::from("x"))
                .unwrap(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = imports
        .depot
        .send(
            Request::put("/api/v1/admin/imports/files/a.gba")
                .header(header::COOKIE, &imports.session.0)
                .body(Body::from("x"))
                .unwrap(),
        )
        .await;
    assert_eq!(error_code(response).await, ApiErrorCode::Forbidden);
}

#[tokio::test]
async fn imports_are_off_without_a_folder() {
    let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
    let session = depot.sign_in().await;
    let inbox: patina_core::api::ImportInbox = body(
        depot
            .send(admin_request(
                Method::GET,
                "/api/v1/admin/imports",
                &session,
                None,
            ))
            .await,
    )
    .await;
    assert!(!inbox.is_enabled);
    let response = depot
        .send(upload_request("a.gba", &session, b"x".to_vec()))
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
}

// System files: listed and served only to people who can play the platform.

impl Library {
    async fn client_system_files(&self) -> Vec<patina_core::api::DepotSystemFile> {
        body(
            self.depot
                .send(client_request("/api/v1/system-files", &self.key))
                .await,
        )
        .await
    }

    async fn limit_access_to(&self, game_ids: &[&str]) {
        let users: Vec<DepotUser> = body(
            self.depot
                .send(admin_request(
                    Method::GET,
                    "/api/v1/admin/users",
                    &self.session,
                    None,
                ))
                .await,
        )
        .await;
        let response = self
            .depot
            .send(admin_request(
                Method::PUT,
                &format!("/api/v1/admin/users/{}/access", users[0].id),
                &self.session,
                Some(&json!({ "can_see_all_games": false, "game_ids": game_ids })),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
    }
}

fn system_file_request(id: &str, path: &str, key: &str) -> Request<Body> {
    client_request(
        &format!(
            "/api/v1/system-files/{id}/file?path={}",
            crate::validate::percent_encode(path)
        ),
        key,
    )
}

#[tokio::test]
async fn system_files_are_served_to_people_who_see_all_games() {
    let library = library().await;
    assert_eq!(
        library.admin_games().await.len(),
        2,
        "system files are not games"
    );
    assert!(library.client_games().await.is_empty());

    let files = library.client_system_files().await;
    let [bios] = files.as_slice() else {
        panic!("one system file: {files:?}")
    };
    assert_eq!(bios.kind, patina_core::system::SystemFileKind::Ps2Bios);
    let detail: patina_core::api::DepotSystemFileDetail = body(
        library
            .depot
            .send(client_request(
                &format!("/api/v1/system-files/{}", bios.id),
                &library.key,
            ))
            .await,
    )
    .await;
    assert_eq!(detail.files.len(), 1);
    let response = library
        .depot
        .send(system_file_request(
            &bios.id,
            &detail.files[0].path,
            &library.key,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let checksum = response.headers()[crate::routes::client::CHECKSUM_HEADER]
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(checksum, detail.files[0].blake3);
    assert_eq!(bytes_of(response).await, PS2_BIOS_STAND_IN);

    // A system file id is not a game id.
    let as_game = library
        .depot
        .send(client_request(
            &format!("/api/v1/games/{}", bios.id),
            &library.key,
        ))
        .await;
    assert_eq!(as_game.status(), StatusCode::NOT_FOUND);

    let admin: Vec<patina_core::api::AdminSystemFile> = body(
        library
            .depot
            .send(admin_request(
                Method::GET,
                "/api/v1/admin/system-files",
                &library.session,
                None,
            ))
            .await,
    )
    .await;
    assert_eq!(admin.len(), 1);
    assert!(admin[0].is_hashed);
}

#[tokio::test]
async fn system_files_follow_the_platforms_a_person_can_play() {
    let library = library().await;
    let bios_id = library.client_system_files().await[0].id.clone();
    let demo = library.game_id("Homebrew Demo").await;
    let response = library
        .patch_game(&demo, json!({ "status": "ready" }))
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    // A Game Boy Advance game does not open PlayStation 2 system files.
    library.limit_access_to(&[&demo]).await;
    assert!(library.client_system_files().await.is_empty());
    let hidden = library
        .depot
        .send(system_file_request(&bios_id, "scph-test.bin", &library.key))
        .await;
    assert_eq!(hidden.status(), StatusCode::NOT_FOUND);
    let detail = library
        .depot
        .send(client_request(
            &format!("/api/v1/system-files/{bios_id}"),
            &library.key,
        ))
        .await;
    assert_eq!(detail.status(), StatusCode::NOT_FOUND);

    // A PlayStation 2 game does.
    let ps2_game = library
        ._storage
        .path()
        .join("ps2/iso/Ps2 Demo/Ps2 Demo.iso");
    std::fs::create_dir_all(ps2_game.parent().unwrap()).unwrap();
    std::fs::write(&ps2_game, [0_u8; 4096]).unwrap();
    assert!(crate::library::scan(&library.depot.state).await);
    crate::library::hash_pending(&library.depot.state).await;
    let ps2_id = library.game_id("Ps2 Demo").await;
    let response = library
        .patch_game(&ps2_id, json!({ "status": "ready" }))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    library.limit_access_to(&[&demo, &ps2_id]).await;
    let files = library.client_system_files().await;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].id, bios_id);
}

// Builds: a new version folder is an update; the previous build stays.

fn build_file_request(game_id: &str, path: &str, build: &str, key: &str) -> Request<Body> {
    client_request(
        &format!(
            "/api/v1/games/{game_id}/file?path={}&build={build}",
            crate::validate::percent_encode(path)
        ),
        key,
    )
}

#[tokio::test]
async fn a_new_build_becomes_the_update_and_the_previous_one_stays() {
    let library = library().await;
    let quest = library.publish_pc_game().await;
    library.limit_access_to(&[&quest]).await;

    let new_dir = library._storage.path().join("pc/native/Patina Quest v2.0");
    std::fs::create_dir_all(&new_dir).unwrap();
    std::fs::write(new_dir.join("Patina Quest.exe"), b"MZ patina quest 2.0").unwrap();
    assert!(crate::library::scan(&library.depot.state).await);
    crate::library::hash_pending(&library.depot.state).await;

    let admin = library.admin_games().await;
    let new_build = admin
        .iter()
        .find(|game| game.version.as_deref() == Some("2.0"))
        .unwrap()
        .clone();
    assert_eq!(new_build.family_id, quest);
    assert_eq!(new_build.title, "Patina Quest");
    assert_eq!(new_build.executable.as_deref(), Some("Patina Quest.exe"));
    assert_eq!(new_build.status, patina_core::api::GameStatus::Review);
    assert_eq!(new_build.build_count, 2);
    // In review, launchers still get the first build.
    let games = library.client_games().await;
    assert_eq!(
        (games[0].id.as_str(), games[0].build_id.as_str()),
        (quest.as_str(), quest.as_str())
    );

    let response = library
        .patch_game(&new_build.id, json!({ "status": "ready" }))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let games = library.client_games().await;
    assert_eq!(games.len(), 1, "one game, whatever its builds");
    assert_eq!(games[0].id, quest, "the game keeps its id");
    assert_eq!(games[0].build_id, new_build.id);
    assert_eq!(games[0].version.as_deref(), Some("2.0"));

    let detail: patina_core::api::DepotGameDetail = body(
        library
            .depot
            .send(client_request(
                &format!("/api/v1/games/{quest}"),
                &library.key,
            ))
            .await,
    )
    .await;
    assert_eq!(detail.builds.len(), 2);
    assert!(detail.builds[0].is_current && detail.builds[0].id == new_build.id);
    let newest = library
        .depot
        .send(file_request(&quest, "Patina Quest.exe", &library.key))
        .await;
    assert_eq!(bytes_of(newest).await, b"MZ patina quest 2.0");
    let previous = library
        .depot
        .send(build_file_request(
            &quest,
            "Patina Quest.exe",
            &quest,
            &library.key,
        ))
        .await;
    assert_eq!(bytes_of(previous).await, PC_GAME_EXE);
    let foreign = library
        .depot
        .send(build_file_request(
            &quest,
            "Patina Quest.exe",
            "not-a-build",
            &library.key,
        ))
        .await;
    assert_eq!(foreign.status(), StatusCode::NOT_FOUND);

    let delete = |id: String| {
        admin_request(
            Method::DELETE,
            &format!("/api/v1/admin/games/{id}"),
            &library.session,
            None,
        )
    };
    let refused = library.depot.send(delete(new_build.id.clone())).await;
    assert_eq!(
        refused.status(),
        StatusCode::CONFLICT,
        "the current build stays"
    );
    let deleted = library.depot.send(delete(quest.clone())).await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    assert!(
        !library
            ._storage
            .path()
            .join("pc/native/Patina Quest/Patina Quest.exe")
            .exists()
    );
    // Access was given to the game, not to the deleted build.
    let games = library.client_games().await;
    assert_eq!(
        (games[0].id.as_str(), games[0].build_id.as_str()),
        (quest.as_str(), new_build.id.as_str())
    );
    let last = library.depot.send(delete(new_build.id.clone())).await;
    assert_eq!(
        last.status(),
        StatusCode::CONFLICT,
        "a game's only build stays"
    );
}

fn client_json(method: Method, uri: &str, key: &str, value: Option<&Value>) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(value.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .unwrap()
}

impl Library {
    async fn ask(&self, key: &str, value: Value) -> Response<Body> {
        self.depot
            .send(client_json(
                Method::POST,
                "/api/v1/requests",
                key,
                Some(&value),
            ))
            .await
    }

    async fn followed(&self, key: &str) -> Vec<patina_core::requests::DepotRequest> {
        body(
            self.depot
                .send(client_request("/api/v1/requests", key))
                .await,
        )
        .await
    }

    async fn owner_requests(&self) -> Vec<patina_core::requests::AdminRequest> {
        body(
            self.depot
                .send(admin_request(
                    Method::GET,
                    "/api/v1/admin/requests",
                    &self.session,
                    None,
                ))
                .await,
        )
        .await
    }

    async fn owner_action(&self, request_id: i64, action: &str, value: Value) -> StatusCode {
        self.depot
            .send(admin_request(
                Method::POST,
                &format!("/api/v1/admin/requests/{request_id}/{action}"),
                &self.session,
                Some(&value),
            ))
            .await
            .status()
    }

    async fn set_access(&self, user_id: i64, game_ids: &[&str]) {
        let response = self
            .depot
            .send(admin_request(
                Method::PUT,
                &format!("/api/v1/admin/users/{user_id}/access"),
                &self.session,
                Some(&json!({ "can_see_all_games": false, "game_ids": game_ids })),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
    }
}

#[tokio::test]
async fn a_request_goes_from_asked_to_ready_and_grants_the_game() {
    use patina_core::requests::{OpenRequest, RequestKind, RequestStatus};
    let library = library().await;
    let alex = new_key(&library.depot, &library.session, "alex").await;
    let users: Vec<DepotUser> = body(
        library
            .depot
            .send(admin_request(
                Method::GET,
                "/api/v1/admin/users",
                &library.session,
                None,
            ))
            .await,
    )
    .await;
    for user in &users {
        library.set_access(user.id, &[]).await;
    }
    let celeste = json!({
        "kind": "game", "title": "Celeste", "platform": "pc",
        "catalog_key": "steam:504230", "note": "For the weekend."
    });

    let response = library.ask(&library.key, celeste.clone()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let asked: patina_core::requests::DepotRequest = body(response).await;
    assert_eq!(asked.status, RequestStatus::Requested);
    assert!(asked.is_requester);
    assert_eq!(asked.events.len(), 1);
    let again: patina_core::requests::DepotRequest =
        body(library.ask(&library.key, celeste).await).await;
    assert_eq!(
        (again.id, again.follower_count),
        (asked.id, 1),
        "a double click asks once"
    );

    // Alex finds the open request, then joins it by name alone.
    let open: Option<OpenRequest> = body(
        library
            .depot
            .send(client_request(
                "/api/v1/requests/open?catalog_key=steam:504230",
                &alex.secret,
            ))
            .await,
    )
    .await;
    assert_eq!(open.map(|open| open.id), Some(asked.id));
    let joined: patina_core::requests::DepotRequest = body(
        library
            .ask(
                &alex.secret,
                json!({ "kind": "game", "title": " celeste ", "platform": "pc" }),
            )
            .await,
    )
    .await;
    assert_eq!(joined.id, asked.id);
    assert!(!joined.is_requester);
    assert_eq!(joined.follower_count, 2);

    // Nobody sees or withdraws a request they do not follow.
    let response = library
        .depot
        .send(client_json(
            Method::DELETE,
            "/api/v1/requests/9999",
            &alex.secret,
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = library
        .depot
        .send(
            Request::get("/api/v1/requests")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = library
        .depot
        .send(
            Request::get("/api/v1/admin/requests")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let owner_view = library.owner_requests().await;
    assert_eq!(owner_view.len(), 1);
    let names: Vec<_> = owner_view[0]
        .followers
        .iter()
        .map(|follower| (follower.is_requester, follower.note.clone()))
        .collect();
    assert_eq!(
        names,
        vec![(true, Some("For the weekend.".to_owned())), (false, None)]
    );

    assert_eq!(
        library.owner_action(asked.id, "approve", json!({})).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        library.owner_action(asked.id, "approve", json!({})).await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        library.owner_action(asked.id, "fulfil", json!({})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a game request needs its game"
    );
    let quest = library.publish_pc_game().await;
    assert!(library.client_games().await.is_empty());
    assert_eq!(
        library
            .owner_action(asked.id, "fulfil", json!({ "game_id": quest }))
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        library.client_games().await.len(),
        1,
        "fulfilling grants the game"
    );
    let ready = &library.followed(&alex.secret).await[0];
    assert_eq!(ready.status, RequestStatus::Ready);
    assert_eq!(ready.game_id.as_deref(), Some(quest.as_str()));
    let steps: Vec<_> = ready.events.iter().map(|event| event.status).collect();
    assert_eq!(
        steps,
        vec![
            RequestStatus::Requested,
            RequestStatus::Approved,
            RequestStatus::Ready
        ]
    );
    assert_eq!(
        library.owner_action(asked.id, "decline", json!({})).await,
        StatusCode::CONFLICT
    );

    // A game the person can already download is not requested again.
    let response = library
        .ask(
            &library.key,
            json!({ "kind": "game", "title": "Patina Quest", "platform": "pc" }),
        )
        .await;
    assert_eq!(error_code(response).await, ApiErrorCode::Conflict);
    let response = library
        .ask(
            &library.key,
            json!({ "kind": "game", "title": "", "platform": "pc" }),
        )
        .await;
    assert_eq!(error_code(response).await, ApiErrorCode::InvalidInput);

    // Withdrawn by its only follower, a request is cancelled.
    let hades: patina_core::requests::DepotRequest = body(
        library
            .ask(
                &library.key,
                json!({ "kind": "game", "title": "Hades", "platform": "pc" }),
            )
            .await,
    )
    .await;
    let response = library
        .depot
        .send(client_json(
            Method::DELETE,
            &format!("/api/v1/requests/{}", hades.id),
            &library.key,
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let cancelled = library
        .owner_requests()
        .await
        .into_iter()
        .find(|request| request.id == hades.id)
        .unwrap();
    assert_eq!(cancelled.status, RequestStatus::Cancelled);

    // A declined system file request shows the owner's reason.
    let bios: patina_core::requests::DepotRequest = body(
        library
            .ask(
                &alex.secret,
                json!({ "kind": "system_file", "platform": "ps2", "system_kind": "ps2_bios" }),
            )
            .await,
    )
    .await;
    assert_eq!(bios.kind, RequestKind::SystemFile);
    let dashboard: patina_core::api::Dashboard = body(
        library
            .depot
            .send(admin_request(
                Method::GET,
                "/api/v1/admin/dashboard",
                &library.session,
                None,
            ))
            .await,
    )
    .await;
    assert_eq!(dashboard.pending.requests_to_approve, 1);
    assert_eq!(
        library
            .owner_action(
                bios.id,
                "decline",
                json!({ "reason": "Dump it from your console." })
            )
            .await,
        StatusCode::NO_CONTENT
    );
    let declined = library
        .followed(&alex.secret)
        .await
        .into_iter()
        .find(|request| request.id == bios.id)
        .unwrap();
    assert_eq!(declined.status, RequestStatus::Declined);
    assert_eq!(
        declined.decline_reason.as_deref(),
        Some("Dump it from your console.")
    );
}

#[tokio::test]
async fn one_person_follows_a_bounded_number_of_open_requests() {
    use patina_core::requests::MAX_OPEN_REQUESTS_PER_PERSON;
    let library = library().await;
    for number in 0..MAX_OPEN_REQUESTS_PER_PERSON {
        let response = library
            .ask(
                &library.key,
                json!({ "kind": "game", "title": format!("Game {number}"), "platform": "pc" }),
            )
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
    }
    let response = library
        .ask(
            &library.key,
            json!({ "kind": "game", "title": "One more", "platform": "pc" }),
        )
        .await;
    assert_eq!(error_code(response).await, ApiErrorCode::Conflict);
}

mod live_events {
    use super::*;
    use futures_util::StreamExt;
    use patina_core::events::LiveEvent;
    use patina_core::requests::RequestStatus;
    use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

    type Socket = tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >;
    const WAIT: std::time::Duration = std::time::Duration::from_secs(5);

    /// Serves the real router on a loopback port, plain HTTP for the test.
    async fn serve(depot: &Depot) -> SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = router(depot.state.clone()).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, app).await });
        address
    }

    async fn connect(address: SocketAddr, key: Option<&str>) -> Result<Socket, tungstenite::Error> {
        let mut request = format!("ws://{address}/api/v1/events")
            .into_client_request()
            .unwrap();
        if let Some(key) = key {
            request.headers_mut().insert(
                header::AUTHORIZATION,
                format!("Bearer {key}").parse().unwrap(),
            );
        }
        tokio_tungstenite::connect_async(request)
            .await
            .map(|(socket, _)| socket)
    }

    async fn next_event(socket: &mut Socket) -> LiveEvent {
        loop {
            let message = tokio::time::timeout(WAIT, socket.next())
                .await
                .expect("an event in time")
                .expect("the socket stays open")
                .unwrap();
            if let tungstenite::Message::Text(text) = message {
                return serde_json::from_str(&text).unwrap();
            }
        }
    }

    #[tokio::test]
    async fn a_restart_closes_live_connections() {
        let library = library().await;
        let address = serve(&library.depot).await;
        let mut socket = connect(address, Some(&library.key)).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert_eq!(library.depot.state.live.connection_count(), 1);
        library.depot.state.run.end();
        let closed = tokio::time::timeout(WAIT, socket.next()).await.unwrap();
        assert!(matches!(
            closed,
            Some(Ok(tungstenite::Message::Close(_))) | None
        ));
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert_eq!(library.depot.state.live.connection_count(), 0);
    }

    #[tokio::test]
    async fn followers_hear_about_their_request_and_nobody_else_does() {
        let library = library().await;
        let alex = new_key(&library.depot, &library.session, "alex").await;
        let address = serve(&library.depot).await;

        let refused = connect(address, None).await;
        assert!(
            matches!(refused, Err(tungstenite::Error::Http(ref response)) if response.status() == StatusCode::UNAUTHORIZED),
            "no key, no events"
        );

        let response = library
            .ask(
                &library.key,
                json!({ "kind": "game", "title": "Celeste", "platform": "pc" }),
            )
            .await;
        let asked: patina_core::requests::DepotRequest = body(response).await;
        let mut follower = connect(address, Some(&library.key)).await.unwrap();
        let mut other = connect(address, Some(&alex.secret)).await.unwrap();
        // The upgrade finishes before the server subscribes: let it settle.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;

        assert_eq!(
            library.owner_action(asked.id, "approve", json!({})).await,
            StatusCode::NO_CONTENT
        );
        library
            .depot
            .state
            .live
            .publish(crate::live::Audience::Everyone, LiveEvent::LibraryChanged);

        assert_eq!(
            next_event(&mut follower).await,
            LiveEvent::RequestChanged {
                request_id: asked.id,
                title: "Celeste".to_owned(),
                status: RequestStatus::Approved,
            }
        );
        assert_eq!(next_event(&mut follower).await, LiveEvent::LibraryChanged);
        assert_eq!(
            next_event(&mut other).await,
            LiveEvent::LibraryChanged,
            "someone who does not follow the request hears only the shared event"
        );
    }
}

mod screenshots {
    use super::*;
    use patina_core::screenshots::{DepotScreenshot, ImageFormat, SCREENSHOT_CHECKSUM_HEADER};

    const GAME: &str = "pc%3Aceleste";

    fn sha256(bytes: &[u8]) -> String {
        use sha2::Digest;
        sha2::Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn delete_request(uri: &str, key: &str) -> Request<Body> {
        Request::delete(uri)
            .header(header::AUTHORIZATION, format!("Bearer {key}"))
            .body(Body::empty())
            .unwrap()
    }

    fn upload(key: &str, bytes: &[u8], taken_at: i64) -> Request<Body> {
        Request::post(format!(
            "/api/v1/screenshots?game_key={GAME}&taken_at={taken_at}"
        ))
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .header(SCREENSHOT_CHECKSUM_HEADER, sha256(bytes))
        .body(Body::from(bytes.to_vec()))
        .unwrap()
    }

    #[tokio::test]
    async fn screenshots_are_private_images() {
        let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
        let session = depot.sign_in().await;
        let alex = new_key(&depot, &session, "alex").await.secret;
        let sam = new_key(&depot, &session, "sam").await.secret;
        let png = b"\x89PNG\r\n\x1a\n picture data".to_vec();

        let response = depot.send(upload(&alex, &png, 1_700_000_000)).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let stored: DepotScreenshot = body(response).await;
        assert_eq!(stored.format, ImageFormat::Png);
        assert_eq!(stored.game_key, "pc:celeste");
        let again = depot.send(upload(&alex, &png, 1_700_000_000)).await;
        assert_eq!(
            again.status(),
            StatusCode::OK,
            "the same picture is kept once"
        );

        let listed: Vec<DepotScreenshot> = body(
            depot
                .send(client_request(
                    &format!("/api/v1/screenshots?game_key={GAME}"),
                    &alex,
                ))
                .await,
        )
        .await;
        assert_eq!(listed, std::slice::from_ref(&stored));
        let file_uri = format!("/api/v1/screenshots/{}/file", stored.id);
        let response = depot.send(client_request(&file_uri, &alex)).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/png"
        );
        assert_eq!(
            response
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .unwrap(),
            "nosniff"
        );

        let others: Vec<DepotScreenshot> = body(
            depot
                .send(client_request("/api/v1/screenshots", &sam))
                .await,
        )
        .await;
        assert!(others.is_empty());
        assert_eq!(
            depot.send(client_request(&file_uri, &sam)).await.status(),
            StatusCode::NOT_FOUND
        );
        let response = depot
            .send(delete_request(
                &format!("/api/v1/screenshots/{}", stored.id),
                &sam,
            ))
            .await;
        assert_eq!(
            response.status(),
            StatusCode::NOT_FOUND,
            "only its person deletes it"
        );

        let response = depot
            .send(delete_request(
                &format!("/api/v1/screenshots/{}", stored.id),
                &alex,
            ))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            depot.send(client_request(&file_uri, &alex)).await.status(),
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn refuses_files_that_are_not_pictures() {
        let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
        let session = depot.sign_in().await;
        let alex = new_key(&depot, &session, "alex").await.secret;
        let svg = b"<svg onload=alert(1)></svg>".to_vec();
        let response = depot.send(upload(&alex, &svg, 1_700_000_000)).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let png = b"\x89PNG\r\n\x1a\n picture data".to_vec();
        let response = depot.send(upload(&alex, &png, 100)).await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "a wrong clock"
        );
        let mut wrong = upload(&alex, &png, 1_700_000_000);
        wrong
            .headers_mut()
            .insert(SCREENSHOT_CHECKSUM_HEADER, "0".repeat(64).parse().unwrap());
        assert_eq!(
            depot.send(wrong).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let listed: Vec<DepotScreenshot> = body(
            depot
                .send(client_request("/api/v1/screenshots", &alex))
                .await,
        )
        .await;
        assert!(listed.is_empty());
    }
}

mod saves {
    use super::*;
    use patina_core::saves::{SAVE_CHECKSUM_HEADER, SaveSnapshot};
    use std::io::Write;

    const GAME: &str = "pc%3Ahollow%20knight";

    /// A real snapshot archive made by the saves crate.
    fn snapshot_bytes() -> (Vec<u8>, String) {
        let folder = tempfile::tempdir().unwrap();
        let save = folder.path().join("user1.dat");
        std::fs::write(&save, "slot 1").unwrap();
        let files = vec![patina_saves::SaveFile {
            path: save,
            portable: "<winLocalAppDataLow>/Team Cherry/Hollow Knight/user1.dat".to_owned(),
            size_bytes: 6,
            modified: 1_700_000_000,
        }];
        let archive = folder.path().join("snapshot.zip");
        let summary = patina_saves::snapshot::create(&files, &archive).unwrap();
        (std::fs::read(archive).unwrap(), summary.checksum)
    }

    fn upload(key: &str, bytes: Vec<u8>, checksum: &str) -> Request<Body> {
        Request::post(format!(
            "/api/v1/saves?game_key={GAME}&saved_at=1700000000&device_name=Steam%20Deck&playtime_minutes=90&file_count=1"
        ))
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .header(SAVE_CHECKSUM_HEADER, checksum)
        .body(Body::from(bytes))
        .unwrap()
    }

    #[tokio::test]
    async fn snapshots_are_private_to_their_person() {
        let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
        let session = depot.sign_in().await;
        let alex = new_key(&depot, &session, "alex").await.secret;
        let sam = new_key(&depot, &session, "sam").await.secret;
        let (bytes, checksum) = snapshot_bytes();

        let response = depot.send(upload(&alex, bytes.clone(), &checksum)).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let stored: SaveSnapshot = body(response).await;
        assert_eq!(stored.game_key, "pc:hollow knight");
        assert_eq!(stored.device_name, "Steam Deck");

        let again = depot.send(upload(&alex, bytes, &checksum)).await;
        assert_eq!(again.status(), StatusCode::OK, "a retry is stored once");

        let listed: Vec<SaveSnapshot> = body(
            depot
                .send(client_request(
                    &format!("/api/v1/saves?game_key={GAME}"),
                    &alex,
                ))
                .await,
        )
        .await;
        assert_eq!(listed, std::slice::from_ref(&stored));

        let file_uri = format!("/api/v1/saves/{}/file", stored.id);
        let response = depot.send(client_request(&file_uri, &alex)).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(SAVE_CHECKSUM_HEADER).unwrap(),
            checksum.as_str()
        );

        let others: Vec<SaveSnapshot> = body(
            depot
                .send(client_request(
                    &format!("/api/v1/saves?game_key={GAME}"),
                    &sam,
                ))
                .await,
        )
        .await;
        assert!(others.is_empty(), "another person sees none of them");
        let response = depot.send(client_request(&file_uri, &sam)).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn refuses_damaged_or_foreign_uploads() {
        let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
        let session = depot.sign_in().await;
        let alex = new_key(&depot, &session, "alex").await.secret;
        let (mut bytes, checksum) = snapshot_bytes();

        let wrong = depot
            .send(upload(&alex, bytes.clone(), &"0".repeat(64)))
            .await;
        assert_eq!(
            wrong.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "the checksum must match"
        );

        let mut zip = Vec::new();
        {
            let mut writer = zip::ZipWriter::new(std::io::Cursor::new(&mut zip));
            writer
                .start_file("notes.txt", zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"not a snapshot").unwrap();
            writer.finish().unwrap();
        }
        let zip_checksum = sha256_hex(&zip);
        let foreign = depot.send(upload(&alex, zip, &zip_checksum)).await;
        assert_eq!(
            foreign.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "only snapshots are kept"
        );

        bytes.truncate(10);
        let cut = depot.send(upload(&alex, bytes, &checksum)).await;
        assert_eq!(cut.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let listed: Vec<SaveSnapshot> = body(
            depot
                .send(client_request(
                    &format!("/api/v1/saves?game_key={GAME}"),
                    &alex,
                ))
                .await,
        )
        .await;
        assert!(listed.is_empty());

        let bad_key = depot
            .send(client_request(
                "/api/v1/saves?game_key=..%2F..%2Fetc",
                &alex,
            ))
            .await;
        assert_eq!(bad_key.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let no_key = depot
            .send(
                Request::get(format!("/api/v1/saves?game_key={GAME}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
        assert_eq!(no_key.status(), StatusCode::UNAUTHORIZED);
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        use sha2::Digest;
        sha2::Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

mod lan {
    use super::*;
    use patina_core::lan::{LanPeer, LanTicketGrant};

    const FINGERPRINT_HEX: &str =
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn json_with_key(method: Method, uri: &str, key: &str, value: &Value) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {key}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(value.to_string()))
            .unwrap()
    }

    fn registration(build_ids: &[&str], scope: &str) -> Value {
        json!({
            "addresses": ["192.168.1.20"],
            "port": 47_630,
            "fingerprint": FINGERPRINT_HEX,
            "scope": scope,
            "build_ids": build_ids,
        })
    }

    async fn user_id(library: &Library, username: &str) -> i64 {
        let users: Vec<DepotUser> = body(
            library
                .depot
                .send(admin_request(
                    Method::GET,
                    "/api/v1/admin/users",
                    &library.session,
                    None,
                ))
                .await,
        )
        .await;
        users
            .into_iter()
            .find(|user| user.username == username)
            .unwrap()
            .id
    }

    async fn second_key(library: &Library, user: i64) -> String {
        let response = library
            .depot
            .send(admin_request(
                Method::POST,
                &format!("/api/v1/admin/users/{user}/keys"),
                &library.session,
                Some(&json!({ "label": "Desktop" })),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        body::<CreatedKey>(response).await.secret
    }

    async fn peers(library: &Library, key: &str, build: &str) -> Response<Body> {
        library
            .depot
            .send(client_request(
                &format!("/api/v1/lan/peers?build_id={build}"),
                key,
            ))
            .await
    }

    async fn check(library: &Library, key: &str, ticket: &str) -> Response<Body> {
        library
            .depot
            .send(json_with_key(
                Method::POST,
                "/api/v1/lan/tickets/check",
                key,
                &json!({ "ticket": ticket }),
            ))
            .await
    }

    #[tokio::test]
    async fn peers_follow_the_sharers_scope_and_tickets_bind_one_peer() {
        let library = library().await;
        library.publish_pc_game().await;
        let build = library.client_games().await[0].build_id.clone();
        let sam = user_id(&library, "sam").await;
        let sam_desktop = second_key(&library, sam).await;
        let alex = new_key(&library.depot, &library.session, "alex")
            .await
            .secret;

        let shared = library
            .depot
            .send(json_with_key(
                Method::PUT,
                "/api/v1/lan/peer",
                &library.key,
                &registration(&[&build, "not-a-build"], "own_devices"),
            ))
            .await;
        assert_eq!(shared.status(), StatusCode::NO_CONTENT);

        let for_alex: Vec<LanPeer> = body(peers(&library, &alex, &build).await).await;
        assert!(for_alex.is_empty(), "own devices only");
        let for_sam: Vec<LanPeer> = body(peers(&library, &sam_desktop, &build).await).await;
        assert_eq!(for_sam.len(), 1);
        assert_eq!(for_sam[0].fingerprint, FINGERPRINT_HEX);
        let for_itself: Vec<LanPeer> = body(peers(&library, &library.key, &build).await).await;
        assert!(for_itself.is_empty(), "a launcher is never its own peer");

        let ticket = &for_sam[0].ticket;
        let good = check(&library, &library.key, ticket).await;
        assert_eq!(good.status(), StatusCode::OK);
        assert_eq!(body::<LanTicketGrant>(good).await.build_id, build);
        assert_eq!(
            check(&library, &alex, ticket).await.status(),
            StatusCode::NOT_FOUND,
            "another peer's ticket"
        );
        assert_eq!(
            check(&library, &library.key, "made-up").await.status(),
            StatusCode::NOT_FOUND
        );

        let wider = library
            .depot
            .send(json_with_key(
                Method::PUT,
                "/api/v1/lan/peer",
                &library.key,
                &registration(&[&build], "depot_people"),
            ))
            .await;
        assert_eq!(wider.status(), StatusCode::NO_CONTENT);
        let for_alex: Vec<LanPeer> = body(peers(&library, &alex, &build).await).await;
        assert_eq!(for_alex.len(), 1, "anyone the Depot allows");

        // Losing access to the game ends the tickets too.
        let alex_id = user_id(&library, "alex").await;
        library.set_access(alex_id, &[]).await;
        assert_eq!(
            check(&library, &library.key, &for_alex[0].ticket)
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            peers(&library, &alex, &build).await.status(),
            StatusCode::NOT_FOUND
        );

        let gone = library
            .depot
            .send(
                Request::delete("/api/v1/lan/peer")
                    .header(header::AUTHORIZATION, format!("Bearer {}", library.key))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
        assert_eq!(gone.status(), StatusCode::NO_CONTENT);
        let after: Vec<LanPeer> = body(peers(&library, &sam_desktop, &build).await).await;
        assert!(after.is_empty());
    }

    #[tokio::test]
    async fn refuses_addresses_outside_the_local_network() {
        let library = library().await;
        let mut public = registration(&[], "own_devices");
        public["addresses"] = json!(["8.8.8.8"]);
        let mut short = registration(&[], "own_devices");
        short["fingerprint"] = json!("ab12");
        for value in [public, short] {
            let response = library
                .depot
                .send(json_with_key(
                    Method::PUT,
                    "/api/v1/lan/peer",
                    &library.key,
                    &value,
                ))
                .await;
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }
    }
}

mod social {
    use super::*;
    use patina_core::social::{Friendship, MyProfile, People, PersonProfile};

    fn send_json(method: Method, uri: &str, key: &str, value: Option<&Value>) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {key}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(value.map_or_else(Body::empty, |value| Body::from(value.to_string())))
            .unwrap()
    }

    struct Pair {
        depot: Depot,
        sam: CreatedKey,
        alex: CreatedKey,
    }

    async fn pair() -> Pair {
        let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
        let session = depot.sign_in().await;
        let sam = new_key(&depot, &session, "sam").await;
        let alex = new_key(&depot, &session, "alex").await;
        Pair { depot, sam, alex }
    }

    async fn people(depot: &Depot, key: &str) -> People {
        let response = depot
            .send(client_request("/api/v1/social/people", key))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        body(response).await
    }

    async fn me(depot: &Depot, key: &str) -> MyProfile {
        body(depot.send(client_request("/api/v1/social/me", key)).await).await
    }

    fn playing(title: &str) -> Value {
        json!({
            "state": "playing",
            "game": { "game_key": format!("pc:{}", title.to_lowercase()), "title": title, "platform": "pc" },
        })
    }

    #[tokio::test]
    async fn friend_requests_are_sent_accepted_and_removed() {
        let Pair { depot, sam, alex } = pair().await;
        let alex_id = me(&depot, &alex.secret).await.profile.person.id;
        let sam_id = me(&depot, &sam.secret).await.profile.person.id;

        let listed = people(&depot, &sam.secret).await;
        assert_eq!(listed.community.len(), 1, "the community is everyone else");
        assert!(listed.friends.is_empty());

        let uri = format!("/api/v1/social/friends/{alex_id}");
        let response = depot
            .send(send_json(Method::POST, &uri, &sam.secret, None))
            .await;
        assert_eq!(body::<Friendship>(response).await, Friendship::RequestSent);
        assert_eq!(people(&depot, &alex.secret).await.incoming[0].id, sam_id);
        assert_eq!(people(&depot, &sam.secret).await.outgoing[0].id, alex_id);

        let back = format!("/api/v1/social/friends/{sam_id}");
        let response = depot
            .send(send_json(Method::POST, &back, &alex.secret, None))
            .await;
        assert_eq!(body::<Friendship>(response).await, Friendship::Friends);
        assert_eq!(people(&depot, &sam.secret).await.friends[0].id, alex_id);
        assert!(people(&depot, &alex.secret).await.incoming.is_empty());

        let response = depot
            .send(send_json(Method::DELETE, &uri, &sam.secret, None))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert!(people(&depot, &alex.secret).await.friends.is_empty());

        let myself = format!("/api/v1/social/friends/{sam_id}");
        let response = depot
            .send(send_json(Method::POST, &myself, &sam.secret, None))
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let response = depot
            .send(send_json(
                Method::POST,
                "/api/v1/social/friends/9999",
                &sam.secret,
                None,
            ))
            .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    async fn befriend(depot: &Depot, first: &str, second: &str) {
        let second_id = me(depot, second).await.profile.person.id;
        let first_id = me(depot, first).await.profile.person.id;
        depot
            .send(send_json(
                Method::POST,
                &format!("/api/v1/social/friends/{second_id}"),
                first,
                None,
            ))
            .await;
        depot
            .send(send_json(
                Method::POST,
                &format!("/api/v1/social/friends/{first_id}"),
                second,
                None,
            ))
            .await;
    }

    mod save_states {
        use super::*;
        use patina_core::emulator_data::SHADER_CACHE_CHECKSUM_HEADER;
        use patina_core::save_states::SharedSaveState;

        fn upload(key: &str, recipient_id: i64, bytes: &[u8]) -> Request<Body> {
            let uri = format!(
                "/api/v1/save-states?recipient_id={recipient_id}&game_key=snes%3Achrono%20trigger\
                 &title=Chrono%20Trigger&rom_crc32=2d206bf7&emulator_id=retroarch\
                 &emulator_version=1.22.2&note=Before%20the%20boss"
            );
            Request::post(uri)
                .header(header::AUTHORIZATION, format!("Bearer {key}"))
                .header(
                    SHADER_CACHE_CHECKSUM_HEADER,
                    blake3::hash(bytes).to_hex().to_string(),
                )
                .header(header::CONTENT_LENGTH, bytes.len())
                .body(Body::from(bytes.to_vec()))
                .unwrap()
        }

        async fn listed(depot: &Depot, key: &str) -> Vec<SharedSaveState> {
            body(depot.send(client_request("/api/v1/save-states", key)).await).await
        }

        #[tokio::test]
        async fn friends_send_states_only_to_each_other() {
            let Pair { depot, sam, alex } = pair().await;
            let alex_id = me(&depot, &alex.secret).await.profile.person.id;
            let state = vec![3_u8; 300 * 1024];

            let refused = depot.send(upload(&sam.secret, alex_id, &state)).await;
            assert_eq!(refused.status(), StatusCode::NOT_FOUND, "not friends yet");

            befriend(&depot, &sam.secret, &alex.secret).await;
            let response = depot.send(upload(&sam.secret, alex_id, &state)).await;
            assert_eq!(response.status(), StatusCode::CREATED);
            let sent: SharedSaveState = body(response).await;
            assert!(sent.is_sent_by_me);
            assert_eq!(sent.note, "Before the boss");
            assert_eq!(sent.size_bytes, 300 * 1024);

            let incoming = listed(&depot, &alex.secret).await;
            assert_eq!(incoming.len(), 1);
            assert!(!incoming[0].is_sent_by_me);
            assert_eq!(incoming[0].rom_crc32, "2d206bf7");

            let file = depot
                .send(client_request(
                    &format!("/api/v1/save-states/{}/file", sent.id),
                    &alex.secret,
                ))
                .await;
            assert_eq!(file.status(), StatusCode::OK);
            assert_eq!(
                file.headers().get(SHADER_CACHE_CHECKSUM_HEADER).unwrap(),
                sent.blake3.as_str()
            );
            let bytes = to_bytes(file.into_body(), MAX_TEST_BODY_BYTES)
                .await
                .unwrap();
            assert_eq!(bytes.len(), state.len());

            let damaged = {
                let mut request = upload(&sam.secret, alex_id, &state);
                *request.body_mut() = Body::from(vec![4_u8; 10]);
                request
                    .headers_mut()
                    .insert(header::CONTENT_LENGTH, 10.into());
                depot.send(request).await
            };
            assert_eq!(damaged.status(), StatusCode::UNPROCESSABLE_ENTITY);

            let uri = format!("/api/v1/save-states/{}", sent.id);
            let removed = depot
                .send(send_json(Method::DELETE, &uri, &alex.secret, None))
                .await;
            assert_eq!(removed.status(), StatusCode::NO_CONTENT);
            assert!(listed(&depot, &sam.secret).await.is_empty());
            let gone = depot
                .send(client_request(&format!("{uri}/file"), &sam.secret))
                .await;
            assert_eq!(gone.status(), StatusCode::NOT_FOUND);
        }
    }

    #[tokio::test]
    async fn progression_shows_with_the_stats() {
        let Pair { depot, sam, alex } = pair().await;
        let sam_id = me(&depot, &sam.secret).await.profile.person.id;
        let summary = json!({
            "level": 2,
            "xp": 150,
            "badges": [{ "badge": "games_beaten", "tier": 1, "earned_at": 10 }],
            "goals": [{ "kind": "beat_games", "target": 12, "progress": 3, "starts_at": 0, "ends_at": 100 }],
        });
        let uri = "/api/v1/social/progression";
        let response = depot
            .send(send_json(Method::PUT, uri, &sam.secret, Some(&summary)))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let mut inflated = summary.clone();
        inflated["level"] = json!(90);
        let response = depot
            .send(send_json(Method::PUT, uri, &sam.secret, Some(&inflated)))
            .await;
        assert_eq!(error_code(response).await, ApiErrorCode::InvalidInput);

        let profile_uri = format!("/api/v1/social/people/{sam_id}");
        let profile: PersonProfile =
            body(depot.send(client_request(&profile_uri, &alex.secret)).await).await;
        assert!(profile.progression.is_none(), "stats are for friends");
        befriend(&depot, &sam.secret, &alex.secret).await;
        let profile: PersonProfile =
            body(depot.send(client_request(&profile_uri, &alex.secret)).await).await;
        let progression = profile.progression.unwrap();
        assert_eq!(progression.level, 2);
        assert_eq!(progression.badges.len(), 1);

        let together: patina_core::progression::TogetherMinutes = body(
            depot
                .send(client_request(&format!("{uri}/together"), &sam.secret))
                .await,
        )
        .await;
        assert_eq!(together.minutes, 0);
    }

    #[tokio::test]
    async fn presence_and_profiles_follow_privacy() {
        let Pair { depot, sam, alex } = pair().await;
        let sam_id = me(&depot, &sam.secret).await.profile.person.id;
        let response = depot
            .send(send_json(
                Method::PUT,
                "/api/v1/social/presence",
                &sam.secret,
                Some(&playing("Celeste")),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let response = depot
            .send(send_json(
                Method::PUT,
                "/api/v1/social/me",
                &sam.secret,
                Some(&json!({ "status_message": "Climbing", "bio": "Hi" })),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        // Not friends: the default (friends) hides presence, status, bio and stats.
        let stranger = people(&depot, &alex.secret).await;
        assert!(stranger.community[0].presence.is_none());
        assert_eq!(stranger.community[0].status_message, "");
        let profile: PersonProfile = body(
            depot
                .send(client_request(
                    &format!("/api/v1/social/people/{sam_id}"),
                    &alex.secret,
                ))
                .await,
        )
        .await;
        assert_eq!(profile.bio, "");
        assert!(profile.stats.is_none());

        befriend(&depot, &sam.secret, &alex.secret).await;
        let friend = &people(&depot, &alex.secret).await.friends[0];
        assert_eq!(friend.status_message, "Climbing");
        let game = friend.presence.as_ref().unwrap().game.as_ref().unwrap();
        assert_eq!(game.title, "Celeste");

        // A hidden game shows as plain online; invisible shows nothing.
        let response = depot
            .send(send_json(
                Method::PUT,
                "/api/v1/social/hidden-games",
                &sam.secret,
                Some(&json!({ "game_key": "pc:celeste", "is_hidden": true })),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let friend = &people(&depot, &alex.secret).await.friends[0];
        assert!(friend.presence.as_ref().unwrap().game.is_none());
        let privacy = json!({
            "profile": "me", "stats": "friends", "activity": "friends",
            "played_together": "friends", "is_invisible": true,
        });
        let response = depot
            .send(send_json(
                Method::PUT,
                "/api/v1/social/privacy",
                &sam.secret,
                Some(&privacy),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let friend = &people(&depot, &alex.secret).await.friends[0];
        assert!(friend.presence.is_none());
        assert_eq!(friend.status_message, "", "the profile is only for Sam now");
        assert_eq!(
            me(&depot, &sam.secret).await.hidden_games,
            vec!["pc:celeste"]
        );
    }

    #[tokio::test]
    async fn switching_games_records_a_session() {
        let Pair { depot, sam, alex } = pair().await;
        let sam_id = me(&depot, &sam.secret).await.profile.person.id;
        befriend(&depot, &sam.secret, &alex.secret).await;
        depot
            .send(send_json(
                Method::PUT,
                "/api/v1/social/presence",
                &sam.secret,
                Some(&playing("Celeste")),
            ))
            .await;
        // Started ten minutes ago, as if the launcher had reported then.
        let ten_minutes_ago = db::now_seconds() - 600;
        sqlx::query!(
            "UPDATE presence SET since = ? WHERE user_id = ?",
            ten_minutes_ago,
            sam_id
        )
        .execute(&depot.state.pool)
        .await
        .unwrap();
        let online = json!({ "state": "online", "game": null });
        depot
            .send(send_json(
                Method::PUT,
                "/api/v1/social/presence",
                &sam.secret,
                Some(&online),
            ))
            .await;
        let profile: PersonProfile = body(
            depot
                .send(client_request(
                    &format!("/api/v1/social/people/{sam_id}"),
                    &alex.secret,
                ))
                .await,
        )
        .await;
        let stats = profile.stats.unwrap();
        assert_eq!(stats.total_minutes, 10);
        assert_eq!(stats.games_played, 1);
        assert_eq!(stats.recent[0].title, "Celeste");
    }

    #[tokio::test]
    async fn bad_social_input_is_refused() {
        let Pair { depot, sam, .. } = pair().await;
        let cases = [
            (
                "/api/v1/social/presence",
                json!({ "state": "playing", "game": null }),
            ),
            (
                "/api/v1/social/presence",
                json!({ "state": "online", "game": { "game_key": "pc:x", "title": "X", "platform": "pc" } }),
            ),
            (
                "/api/v1/social/me",
                json!({ "status_message": "two\nlines", "bio": "" }),
            ),
            (
                "/api/v1/social/hidden-games",
                json!({ "game_key": "../etc", "is_hidden": true }),
            ),
        ];
        for (uri, value) in cases {
            let response = depot
                .send(send_json(Method::PUT, uri, &sam.secret, Some(&value)))
                .await;
            assert_eq!(
                response.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "{uri} {value}"
            );
        }
        let response = depot
            .send(client_request("/api/v1/social/people", "not-a-key"))
            .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    mod feed {
        use super::*;
        use crate::routes::feed::{PlayedSession, record_new_games, record_session};
        use patina_core::feed::{ActivityKind, Comment, FeedPage, GameReviews};
        use patina_core::social::PresenceGame;

        async fn feed(depot: &Depot, key: &str) -> FeedPage {
            let response = depot.send(client_request("/api/v1/social/feed", key)).await;
            assert_eq!(response.status(), StatusCode::OK);
            body(response).await
        }

        fn celeste() -> PresenceGame {
            PresenceGame {
                game_key: "pc:celeste".to_owned(),
                title: "Celeste".to_owned(),
                platform: "pc".to_owned(),
            }
        }

        async fn played(depot: &Depot, user_id: i64, started_at: i64, ended_at: i64) -> bool {
            let game = celeste();
            sqlx::query(
                "INSERT INTO play_sessions (user_id, game_key, game_title, game_platform, started_at, ended_at)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(user_id)
            .bind(&game.game_key)
            .bind(&game.title)
            .bind(&game.platform)
            .bind(started_at)
            .bind(ended_at)
            .execute(&depot.state.pool)
            .await
            .unwrap();
            let session = PlayedSession {
                user_id,
                game: &game,
                started_at,
                ended_at,
            };
            record_session(&depot.state.pool, &session).await.unwrap()
        }

        struct Three {
            depot: Depot,
            sam: CreatedKey,
            alex: CreatedKey,
            kim: CreatedKey,
        }

        /// Sam and Alex are friends; Kim is only in the community.
        async fn three() -> Three {
            let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
            let session = depot.sign_in().await;
            let sam = new_key(&depot, &session, "sam").await;
            let alex = new_key(&depot, &session, "alex").await;
            let kim = new_key(&depot, &session, "kim").await;
            befriend(&depot, &sam.secret, &alex.secret).await;
            Three {
                depot,
                sam,
                alex,
                kim,
            }
        }

        fn post(body: &str, visibility: &str) -> Value {
            json!({ "body": body, "game": null, "visibility": visibility })
        }

        #[tokio::test]
        async fn posts_reactions_and_comments_follow_privacy() {
            let Three {
                depot,
                sam,
                alex,
                kim,
            } = three().await;
            let send = |method, uri: &str, key: &str, value: Option<Value>| {
                send_json(method, uri, key, value.as_ref())
            };
            let response = depot
                .send(send(
                    Method::POST,
                    "/api/v1/social/posts",
                    &sam.secret,
                    Some(post("Beat the summit", "friends")),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::OK);
            let friends_post: patina_core::feed::Activity = body(response).await;
            assert!(friends_post.can_remove);
            depot
                .send(send(
                    Method::POST,
                    "/api/v1/social/posts",
                    &sam.secret,
                    Some(post("Anyone up for netplay?", "community")),
                ))
                .await;
            assert_eq!(feed(&depot, &alex.secret).await.items.len(), 2);
            let seen_by_kim = feed(&depot, &kim.secret).await.items;
            assert_eq!(seen_by_kim.len(), 1, "friends posts stay with friends");
            let community_post = seen_by_kim[0].id;

            let reactions = format!("/api/v1/social/activity/{}/reactions", friends_post.id);
            let gg = json!({ "reaction": "gg", "is_on": true });
            let response = depot
                .send(send(
                    Method::PUT,
                    &reactions,
                    &alex.secret,
                    Some(gg.clone()),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
            let response = depot
                .send(send(Method::PUT, &reactions, &kim.secret, Some(gg)))
                .await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            let for_sam = feed(&depot, &sam.secret).await;
            let entry = for_sam
                .items
                .iter()
                .find(|item| item.id == friends_post.id)
                .unwrap();
            assert_eq!(entry.reactions.len(), 1);
            assert_eq!(entry.reactions[0].count, 1);
            assert!(!entry.reactions[0].is_mine);

            let comments = format!("/api/v1/social/activity/{}/comments", friends_post.id);
            let response = depot
                .send(send(
                    Method::POST,
                    &comments,
                    &alex.secret,
                    Some(json!({ "body": "Congrats" })),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::CREATED);
            let listed: Vec<Comment> =
                body(depot.send(client_request(&comments, &sam.secret)).await).await;
            assert_eq!(listed.len(), 1);
            assert!(listed[0].can_delete, "the entry's author moderates it");
            let response = depot.send(client_request(&comments, &kim.secret)).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            let response = depot
                .send(send(
                    Method::POST,
                    &comments,
                    &alex.secret,
                    Some(json!({ "body": "  " })),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

            let response = depot
                .send(send(
                    Method::DELETE,
                    &format!("/api/v1/social/activity/{community_post}"),
                    &kim.secret,
                    None,
                ))
                .await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
            let response = depot
                .send(send(
                    Method::DELETE,
                    &format!("/api/v1/social/activity/{}", friends_post.id),
                    &sam.secret,
                    None,
                ))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
            assert_eq!(feed(&depot, &alex.secret).await.items.len(), 1);

            let response = depot
                .send(send(
                    Method::POST,
                    "/api/v1/social/posts",
                    &sam.secret,
                    Some(post("Just for me", "me")),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }

        async fn share_stats(depot: &Depot, key: &str) {
            let privacy = json!({
                "profile": "friends", "stats": "community", "activity": "friends",
                "played_together": "friends", "is_invisible": false,
            });
            let response = depot
                .send(send_json(
                    Method::PUT,
                    "/api/v1/social/privacy",
                    key,
                    Some(&privacy),
                ))
                .await;
            assert!(response.status().is_success());
        }

        #[tokio::test]
        async fn recaps_count_only_people_who_share_their_stats() {
            use patina_core::recap::{DepotRecap, PersonalRecap, year_bounds};
            let Three {
                depot,
                sam,
                alex,
                kim,
            } = three().await;
            let sam_id = me(&depot, &sam.secret).await.profile.person.id;
            let alex_id = me(&depot, &alex.secret).await.profile.person.id;
            let kim_id = me(&depot, &kim.secret).await.profile.person.id;
            let start = year_bounds(2025).0 + 100 * 86_400;
            played(&depot, sam_id, start, start + 3600).await;
            played(&depot, alex_id, start + 600, start + 4200).await;
            played(&depot, kim_id, start, start + 7200).await;
            // A session the year before does not count.
            played(
                &depot,
                sam_id,
                start - 365 * 86_400,
                start - 365 * 86_400 + 3600,
            )
            .await;

            let mine: PersonalRecap = body(
                depot
                    .send(client_request(
                        "/api/v1/social/recap?year=2025",
                        &sam.secret,
                    ))
                    .await,
            )
            .await;
            let partner = mine.most_played_with.expect("Alex, a friend");
            assert_eq!(partner.person.id, alex_id);
            let kims: PersonalRecap = body(
                depot
                    .send(client_request(
                        "/api/v1/social/recap?year=2025",
                        &kim.secret,
                    ))
                    .await,
            )
            .await;
            assert!(kims.most_played_with.is_none(), "Kim played alone");

            let depot_recap = |key: String| {
                let depot = &depot;
                async move {
                    let recap: DepotRecap = body(
                        depot
                            .send(client_request("/api/v1/social/depot-recap?year=2025", &key))
                            .await,
                    )
                    .await;
                    recap
                }
            };
            let nobody = depot_recap(kim.secret.clone()).await;
            assert_eq!(nobody.players, 0, "stats are for friends by default");
            assert!(nobody.most_played.is_empty() && nobody.most_active.is_empty());

            share_stats(&depot, &sam.secret).await;
            let one = depot_recap(kim.secret.clone()).await;
            assert_eq!(one.players, 1);
            assert_eq!(one.total_minutes, 60);
            assert_eq!(one.most_active[0].person.id, sam_id);
            assert!(one.played_together.is_empty(), "Alex does not share");

            share_stats(&depot, &alex.secret).await;
            let two = depot_recap(kim.secret.clone()).await;
            assert_eq!(two.players, 2);
            assert_eq!(two.most_played[0].players, 2);
            assert_eq!(two.played_together.len(), 1);
            assert_eq!(two.played_together[0].players, 2);

            let future = depot
                .send(client_request(
                    "/api/v1/social/depot-recap?year=2999",
                    &sam.secret,
                ))
                .await;
            assert_eq!(future.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }

        #[tokio::test]
        async fn friends_on_the_same_game_make_one_played_together_entry() {
            let Three {
                depot,
                sam,
                alex,
                kim,
            } = three().await;
            let sam_id = me(&depot, &sam.secret).await.profile.person.id;
            let alex_id = me(&depot, &alex.secret).await.profile.person.id;
            let start = crate::db::now_seconds() - 4 * 3600;
            assert!(played(&depot, sam_id, start, start + 3600).await);
            assert!(played(&depot, alex_id, start + 600, start + 4200).await);

            let items = feed(&depot, &sam.secret).await.items;
            assert_eq!(items.len(), 1, "the played entries are told together");
            let ActivityKind::PlayedTogether {
                people, minutes, ..
            } = &items[0].kind
            else {
                panic!("expected played together, got {:?}", items[0].kind);
            };
            assert_eq!(people.len(), 2);
            assert_eq!(*minutes, 50);
            assert!(items[0].can_remove);
            assert!(
                feed(&depot, &kim.secret).await.items.is_empty(),
                "activity defaults to friends"
            );

            // A short session the same evening adds to Sam's entry.
            played(&depot, sam_id, start + 7200, start + 7440).await;
            let hide = json!({ "game_key": "pc:celeste", "is_hidden": true });
            depot
                .send(send_json(
                    Method::PUT,
                    "/api/v1/social/hidden-games",
                    &alex.secret,
                    Some(&hide),
                ))
                .await;
            let items = feed(&depot, &sam.secret).await.items;
            assert_eq!(items.len(), 1, "without Alex, Sam's own entry shows");
            let ActivityKind::Played { minutes, .. } = &items[0].kind else {
                panic!("expected played, got {:?}", items[0].kind);
            };
            assert_eq!(*minutes, 64);
            assert!(
                feed(&depot, &alex.secret)
                    .await
                    .items
                    .iter()
                    .all(|item| item
                        .author
                        .as_ref()
                        .is_none_or(|author| author.id != alex_id)),
                "a hidden game leaves the feed"
            );
        }

        #[tokio::test]
        async fn new_games_follow_game_access() {
            let Three {
                depot, sam, alex, ..
            } = three().await;
            let alex_id = me(&depot, &alex.secret).await.profile.person.id;
            let pool = &depot.state.pool;
            sqlx::query(
                "INSERT INTO games (id, family_id, title, platform, format, storage_path, folder, source_key,
                                    status, match_kind, added_at, updated_at)
                 VALUES ('build-1', 'family-1', 'Celeste', 'pc', 'folder', '/s', 'Celeste', 'Celeste',
                         'ready', 'manual', 1, 1)",
            )
            .execute(pool)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO game_files (game_id, path, size_bytes, modified_at, blake3)
                 VALUES ('build-1', 'Celeste.exe', 10, 1, 'aa')",
            )
            .execute(pool)
            .await
            .unwrap();
            sqlx::query("UPDATE users SET can_see_all_games = 0 WHERE id = ?")
                .bind(alex_id)
                .execute(pool)
                .await
                .unwrap();
            assert!(record_new_games(pool).await.unwrap());
            assert!(!record_new_games(pool).await.unwrap(), "one entry per game");
            let items = feed(&depot, &sam.secret).await.items;
            assert!(matches!(
                &items[0].kind,
                ActivityKind::NewGame { depot_game_id, .. } if depot_game_id == "family-1"
            ));
            assert!(feed(&depot, &alex.secret).await.items.is_empty());
        }

        #[tokio::test]
        async fn reviews_are_one_thumb_per_person() {
            let Three {
                depot, sam, alex, ..
            } = three().await;
            let review = |is_positive: bool, text: &str| json!({ "game": celeste(), "is_positive": is_positive, "body": text });
            for (key, value) in [
                (&sam.secret, review(true, "Tight controls")),
                (&alex.secret, review(true, "")),
                (&alex.secret, review(false, "")),
            ] {
                let response = depot
                    .send(send_json(
                        Method::PUT,
                        "/api/v1/social/reviews",
                        key,
                        Some(&value),
                    ))
                    .await;
                assert_eq!(response.status(), StatusCode::NO_CONTENT);
            }
            let uri = "/api/v1/social/reviews?game_key=pc%3Aceleste";
            let summary: GameReviews =
                body(depot.send(client_request(uri, &alex.secret)).await).await;
            assert_eq!((summary.positive, summary.negative), (1, 1));
            assert!(summary.mine.is_some_and(|mine| !mine.is_positive));
            assert_eq!(summary.reviews.len(), 1);
            assert_eq!(summary.reviews[0].body, "Tight controls");

            let response = depot
                .send(send_json(Method::DELETE, uri, &alex.secret, None))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
            let summary: GameReviews =
                body(depot.send(client_request(uri, &sam.secret)).await).await;
            assert_eq!((summary.positive, summary.negative), (1, 0));

            let response = depot
                .send(client_request(
                    "/api/v1/social/reviews?game_key=nope",
                    &sam.secret,
                ))
                .await;
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
            let response = depot
                .send(send_json(
                    Method::PUT,
                    "/api/v1/social/reviews",
                    &sam.secret,
                    Some(&review(true, &"x".repeat(5000))),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }

        #[tokio::test]
        async fn modpacks_are_shared_rated_and_changed_only_by_their_author() {
            use patina_core::modpacks::{Modpack, ModpackSummary};
            let Three {
                depot, sam, alex, ..
            } = three().await;
            let modpack = |config_path: &str| {
                json!({
                    "game": celeste(),
                    "name": "Assist",
                    "description": "Kinder dashes.",
                    "game_version": "1.4",
                    "mods": [
                        { "source": "modio", "source_game": "12", "mod_id": "34", "file_id": "56", "name": "Dash trail", "version": "2", "is_enabled": true },
                        { "source": "nexus", "source_game": "celeste", "mod_id": "7", "file_id": null, "name": "Skins", "version": null, "is_enabled": false }
                    ],
                    "config_files": [{ "path": config_path, "content": "speed=1\n" }]
                })
            };
            let response = depot
                .send(send_json(
                    Method::POST,
                    "/api/v1/modpacks",
                    &sam.secret,
                    Some(&modpack("settings.ini")),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::CREATED);
            let created: ModpackSummary = body(response).await;
            assert_eq!(created.mod_count, 2);
            assert_eq!(created.name, "Assist");

            let response = depot
                .send(send_json(
                    Method::POST,
                    "/api/v1/modpacks",
                    &sam.secret,
                    Some(&modpack("../../outside.ini")),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

            let list: Vec<ModpackSummary> = body(
                depot
                    .send(client_request(
                        "/api/v1/modpacks?game_key=pc%3Aceleste",
                        &alex.secret,
                    ))
                    .await,
            )
            .await;
            assert_eq!(list.len(), 1);
            let uri = format!("/api/v1/modpacks/{}", created.id);
            let read: Modpack = body(depot.send(client_request(&uri, &alex.secret)).await).await;
            assert!(!read.summary.is_mine);
            assert!(created.is_mine);
            assert_eq!(read.mods[0].name, "Dash trail");
            assert_eq!(read.config_files[0].path, "settings.ini");

            let response = depot
                .send(send_json(
                    Method::PUT,
                    &uri,
                    &alex.secret,
                    Some(&modpack("other.ini")),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
            let response = depot
                .send(send_json(Method::DELETE, &uri, &alex.secret, None))
                .await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN);

            let rated: ModpackSummary = body(
                depot
                    .send(send_json(
                        Method::PUT,
                        &format!("{uri}/rating"),
                        &alex.secret,
                        Some(&json!({ "is_positive": true })),
                    ))
                    .await,
            )
            .await;
            assert_eq!(
                (rated.positive, rated.negative, rated.my_rating),
                (1, 0, Some(true))
            );

            let response = depot
                .send(send_json(
                    Method::POST,
                    &format!("{uri}/comments"),
                    &alex.secret,
                    Some(&json!({ "body": "Works with 1.4.1 too" })),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::CREATED);
            let comments: Vec<Comment> = body(
                depot
                    .send(client_request(&format!("{uri}/comments"), &sam.secret))
                    .await,
            )
            .await;
            assert_eq!(comments.len(), 1);
            assert!(
                comments[0].can_delete,
                "the modpack's author may remove comments"
            );

            let response = depot
                .send(send_json(Method::DELETE, &uri, &sam.secret, None))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
            let response = depot.send(client_request(&uri, &alex.secret)).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
        }

        #[tokio::test]
        async fn compatibility_reports_are_one_per_person_and_emulator() {
            use patina_core::compat::{CompatRating, GameCompatibility};
            let Three {
                depot, sam, alex, ..
            } = three().await;
            let report = |emulator: &str, rating: &str, note: &str| json!({ "game": celeste(), "emulator_id": emulator, "rating": rating, "note": note });
            for (key, value) in [
                (&sam.secret, report("pcsx2", "playable", "Fine at 3x")),
                (&sam.secret, report("pcsx2", "perfect", "")),
                (&sam.secret, report("retroarch", "menus", "")),
                (
                    &alex.secret,
                    report("pcsx2", "in_game", "Slow in cutscenes"),
                ),
            ] {
                let response = depot
                    .send(send_json(
                        Method::PUT,
                        "/api/v1/social/compatibility",
                        key,
                        Some(&value),
                    ))
                    .await;
                assert_eq!(response.status(), StatusCode::NO_CONTENT);
            }
            let uri = "/api/v1/social/compatibility?game_key=pc%3Aceleste";
            let seen: GameCompatibility =
                body(depot.send(client_request(uri, &alex.secret)).await).await;
            assert_eq!(seen.mine.len(), 1);
            assert_eq!(seen.mine[0].rating, CompatRating::InGame);
            assert_eq!(seen.reports.len(), 2, "one per emulator, the newest kept");
            assert!(
                seen.reports
                    .iter()
                    .any(|report| report.emulator_id == "pcsx2"
                        && report.rating == CompatRating::Perfect)
            );

            let response = depot
                .send(send_json(
                    Method::DELETE,
                    "/api/v1/social/compatibility?game_key=pc%3Aceleste&emulator_id=retroarch",
                    &sam.secret,
                    None,
                ))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
            let seen: GameCompatibility =
                body(depot.send(client_request(uri, &sam.secret)).await).await;
            assert_eq!(seen.mine.len(), 1);
            assert_eq!(seen.reports.len(), 1);

            for bad in [
                report("PCSX2", "playable", ""),
                report("pcsx2", "great", ""),
                report("pcsx2", "playable", &"x".repeat(600)),
            ] {
                let response = depot
                    .send(send_json(
                        Method::PUT,
                        "/api/v1/social/compatibility",
                        &sam.secret,
                        Some(&bad),
                    ))
                    .await;
                assert!(response.status().is_client_error(), "{bad}");
            }
            let response = depot
                .send(client_request(
                    "/api/v1/social/compatibility?game_key=pc%3Aceleste",
                    "not-a-key",
                ))
                .await;
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        }
    }

    mod chat {
        use super::*;
        use patina_core::chat::{ChatMessage, ChatPage, ChatReport, ChatStatus, Conversation};

        fn message(text: &str) -> Value {
            json!({ "body": text, "game": null })
        }

        async fn send_to(depot: &Depot, key: &str, user_id: i64, text: &str) -> StatusCode {
            depot
                .send(send_json(
                    Method::POST,
                    &format!("/api/v1/chat/conversations/{user_id}"),
                    key,
                    Some(&message(text)),
                ))
                .await
                .status()
        }

        #[tokio::test]
        async fn friends_message_read_delete_and_block() {
            let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
            let session = depot.sign_in().await;
            let sam = new_key(&depot, &session, "sam").await;
            let alex = new_key(&depot, &session, "alex").await;
            let sam_id = me(&depot, &sam.secret).await.profile.person.id;
            let alex_id = me(&depot, &alex.secret).await.profile.person.id;

            assert_eq!(
                send_to(&depot, &sam.secret, alex_id, "Hi").await,
                StatusCode::CONFLICT,
                "only friends message each other"
            );
            befriend(&depot, &sam.secret, &alex.secret).await;
            assert_eq!(
                send_to(&depot, &sam.secret, alex_id, "Netplay tonight?").await,
                StatusCode::CREATED
            );
            assert_eq!(
                send_to(&depot, &sam.secret, alex_id, " ").await,
                StatusCode::UNPROCESSABLE_ENTITY
            );
            assert_eq!(
                send_to(&depot, &sam.secret, sam_id, "Me").await,
                StatusCode::UNPROCESSABLE_ENTITY
            );

            let status: ChatStatus = body(
                depot
                    .send(client_request("/api/v1/chat/status", &alex.secret))
                    .await,
            )
            .await;
            assert_eq!(status.unread, 1);
            let list: Vec<Conversation> = body(
                depot
                    .send(client_request("/api/v1/chat/conversations", &alex.secret))
                    .await,
            )
            .await;
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].person.id, sam_id);
            assert_eq!(list[0].unread, 1);
            assert!(list[0].can_send);

            let thread = format!("/api/v1/chat/conversations/{sam_id}");
            let page: ChatPage =
                body(depot.send(client_request(&thread, &alex.secret)).await).await;
            assert_eq!(page.messages.len(), 1);
            let sent: ChatMessage = page.messages[0].clone();
            assert_eq!(sent.body, "Netplay tonight?");
            let response = depot
                .send(send_json(
                    Method::PUT,
                    &format!("{thread}/read"),
                    &alex.secret,
                    None,
                ))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
            let status: ChatStatus = body(
                depot
                    .send(client_request("/api/v1/chat/status", &alex.secret))
                    .await,
            )
            .await;
            assert_eq!(status.unread, 0);

            let delete = format!("/api/v1/chat/messages/{}", sent.id);
            let response = depot
                .send(send_json(Method::DELETE, &delete, &alex.secret, None))
                .await;
            assert_eq!(
                response.status(),
                StatusCode::FORBIDDEN,
                "only the sender deletes"
            );
            let response = depot
                .send(send_json(Method::DELETE, &delete, &sam.secret, None))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
            let page: ChatPage =
                body(depot.send(client_request(&thread, &alex.secret)).await).await;
            assert!(page.messages[0].is_deleted);
            assert!(page.messages[0].body.is_empty());

            let response = depot
                .send(send_json(
                    Method::PUT,
                    &format!("/api/v1/chat/blocks/{sam_id}"),
                    &alex.secret,
                    Some(&json!({ "is_blocked": true })),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
            assert_eq!(
                send_to(&depot, &sam.secret, alex_id, "Hello?").await,
                StatusCode::CONFLICT
            );
            assert_eq!(
                send_to(&depot, &alex.secret, sam_id, "Bye").await,
                StatusCode::CONFLICT
            );
        }

        #[tokio::test]
        async fn the_owner_reads_only_reports_and_can_mute() {
            let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
            let session = depot.sign_in().await;
            let sam = new_key(&depot, &session, "sam").await;
            let alex = new_key(&depot, &session, "alex").await;
            let sam_id = me(&depot, &sam.secret).await.profile.person.id;
            let alex_id = me(&depot, &alex.secret).await.profile.person.id;
            befriend(&depot, &sam.secret, &alex.secret).await;
            send_to(&depot, &sam.secret, alex_id, "Private plans").await;
            send_to(&depot, &sam.secret, alex_id, "Something rude").await;
            let thread = format!("/api/v1/chat/conversations/{sam_id}");
            let page: ChatPage =
                body(depot.send(client_request(&thread, &alex.secret)).await).await;
            let rude = page.messages[1].id;

            let reports = "/api/v1/admin/chat/reports";
            let listed: Vec<ChatReport> = body(
                depot
                    .send(admin_request(Method::GET, reports, &session, None))
                    .await,
            )
            .await;
            assert!(
                listed.is_empty(),
                "nothing is shown to the owner unreported"
            );
            let report = format!("/api/v1/chat/messages/{rude}/report");
            let response = depot
                .send(send_json(Method::POST, &report, &sam.secret, None))
                .await;
            assert_eq!(
                response.status(),
                StatusCode::NOT_FOUND,
                "a sender cannot report their own"
            );
            let response = depot
                .send(send_json(Method::POST, &report, &alex.secret, None))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
            let listed: Vec<ChatReport> = body(
                depot
                    .send(admin_request(Method::GET, reports, &session, None))
                    .await,
            )
            .await;
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].body, "Something rude");

            let response = depot
                .send(admin_request(
                    Method::DELETE,
                    &format!("/api/v1/admin/chat/messages/{rude}"),
                    &session,
                    None,
                ))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
            let listed: Vec<ChatReport> = body(
                depot
                    .send(admin_request(Method::GET, reports, &session, None))
                    .await,
            )
            .await;
            assert!(listed.is_empty(), "deleting resolves the report");

            let response = depot
                .send(admin_request(
                    Method::PATCH,
                    &format!("/api/v1/admin/users/{sam_id}"),
                    &session,
                    Some(&json!({ "mute_chat_hours": 2 })),
                ))
                .await;
            let user: DepotUser = body(response).await;
            assert!(user.chat_muted_until.is_some());
            assert_eq!(
                send_to(&depot, &sam.secret, alex_id, "Still here").await,
                StatusCode::CONFLICT
            );
            let status: ChatStatus = body(
                depot
                    .send(client_request("/api/v1/chat/status", &sam.secret))
                    .await,
            )
            .await;
            assert_eq!(status.limit, Some(patina_core::chat::ChatLimit::Muted));

            let response = depot
                .send(admin_request(
                    Method::PATCH,
                    &format!("/api/v1/admin/keys/{}", alex.key.id),
                    &session,
                    Some(&json!({ "can_chat": false })),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
            assert_eq!(
                send_to(&depot, &alex.secret, sam_id, "Hi").await,
                StatusCode::CONFLICT
            );
            let response = depot
                .send(send_json(Method::GET, reports, &alex.secret, None))
                .await;
            assert_eq!(
                response.status(),
                StatusCode::UNAUTHORIZED,
                "reports are the owner's"
            );
        }
    }

    mod invites {
        use super::*;
        use patina_core::netplay::GameInvite;

        fn invite(to: &[i64], netplay: Option<Value>) -> Value {
            json!({
                "to_user_ids": to,
                "game": { "game_key": "snes:super mario world", "title": "Super Mario World", "platform": "snes" },
                "netplay": netplay,
            })
        }

        async fn waiting(depot: &Depot, key: &str) -> Vec<GameInvite> {
            body(
                depot
                    .send(client_request("/api/v1/social/invites", key))
                    .await,
            )
            .await
        }

        #[tokio::test]
        async fn friends_invite_each_other_to_netplay() {
            let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
            let session = depot.sign_in().await;
            let sam = new_key(&depot, &session, "sam").await;
            let alex = new_key(&depot, &session, "alex").await;
            let kim = new_key(&depot, &session, "kim").await;
            let alex_id = me(&depot, &alex.secret).await.profile.person.id;
            let kim_id = me(&depot, &kim.secret).await.profile.person.id;
            befriend(&depot, &sam.secret, &alex.secret).await;
            let host = json!({ "address": "100.64.0.7", "port": 55435 });

            let send = |value: Value| {
                send_json(
                    Method::POST,
                    "/api/v1/social/invites",
                    &sam.secret,
                    Some(&value),
                )
            };
            let response = depot.send(send(invite(&[kim_id], None))).await;
            assert_eq!(response.status(), StatusCode::CONFLICT, "only friends");
            let response = depot
                .send(send(invite(
                    &[alex_id],
                    Some(json!({ "address": "127.0.0.1", "port": 55435 })),
                )))
                .await;
            assert_eq!(
                response.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "a loopback host helps nobody"
            );
            let response = depot
                .send(send(invite(&[alex_id], Some(host.clone()))))
                .await;
            assert_eq!(response.status(), StatusCode::CREATED);
            let response = depot.send(send(invite(&[alex_id], Some(host)))).await;
            assert_eq!(response.status(), StatusCode::CREATED);

            let invites = waiting(&depot, &alex.secret).await;
            assert_eq!(invites.len(), 1, "a new invite replaces the old one");
            let netplay = invites[0].netplay.as_ref().unwrap();
            assert_eq!(
                (netplay.address.as_str(), netplay.port),
                ("100.64.0.7", 55435)
            );
            assert!(waiting(&depot, &kim.secret).await.is_empty());

            let close = format!("/api/v1/social/invites/{}", invites[0].id);
            let response = depot
                .send(send_json(Method::DELETE, &close, &kim.secret, None))
                .await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "not theirs");
            let response = depot
                .send(send_json(Method::DELETE, &close, &alex.secret, None))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
            assert!(waiting(&depot, &alex.secret).await.is_empty());
        }
    }

    mod groups {
        use super::*;
        use patina_core::groups::{GroupDetail, GroupMessagePage, GroupRole, GroupSummary};

        struct Members {
            depot: Depot,
            sam: CreatedKey,
            alex: CreatedKey,
            kim: CreatedKey,
        }

        async fn members() -> Members {
            let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
            let session = depot.sign_in().await;
            let sam = new_key(&depot, &session, "sam").await;
            let alex = new_key(&depot, &session, "alex").await;
            let kim = new_key(&depot, &session, "kim").await;
            Members {
                depot,
                sam,
                alex,
                kim,
            }
        }

        async fn status(
            depot: &Depot,
            method: Method,
            uri: &str,
            key: &str,
            value: Option<&Value>,
        ) -> StatusCode {
            depot
                .send(send_json(method, uri, key, value))
                .await
                .status()
        }

        #[tokio::test]
        async fn groups_are_private_to_members_and_invitees() {
            let Members {
                depot,
                sam,
                alex,
                kim,
            } = members().await;
            let alex_id = me(&depot, &alex.secret).await.profile.person.id;
            let kim_id = me(&depot, &kim.secret).await.profile.person.id;
            let created =
                json!({ "name": "Friday racers", "description": "", "banner_game_key": null });
            let response = depot
                .send(send_json(
                    Method::POST,
                    "/api/v1/social/groups",
                    &sam.secret,
                    Some(&created),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::CREATED);
            let group: GroupSummary = body(response).await;
            assert_eq!(group.my_role, Some(GroupRole::Owner));
            let uri = format!("/api/v1/social/groups/{}", group.id);

            assert_eq!(
                status(&depot, Method::GET, &uri, &kim.secret, None).await,
                StatusCode::NOT_FOUND
            );
            let invite = format!("{uri}/invites/{alex_id}");
            assert_eq!(
                status(&depot, Method::POST, &invite, &sam.secret, None).await,
                StatusCode::CREATED
            );
            let listed: Vec<GroupSummary> = body(
                depot
                    .send(client_request("/api/v1/social/groups", &alex.secret))
                    .await,
            )
            .await;
            assert_eq!(listed[0].my_role, None, "invited, not in yet");
            let messages = format!("{uri}/messages");
            assert_eq!(
                status(&depot, Method::GET, &messages, &alex.secret, None).await,
                StatusCode::NOT_FOUND
            );
            assert_eq!(
                status(
                    &depot,
                    Method::POST,
                    &format!("{uri}/join"),
                    &alex.secret,
                    None
                )
                .await,
                StatusCode::OK
            );

            // A member cannot invite; a moderator can.
            let invite_kim = format!("{uri}/invites/{kim_id}");
            assert_eq!(
                status(&depot, Method::POST, &invite_kim, &alex.secret, None).await,
                StatusCode::FORBIDDEN
            );
            let promote = json!({ "role": "moderator" });
            let role = format!("{uri}/members/{alex_id}/role");
            assert_eq!(
                status(&depot, Method::PUT, &role, &sam.secret, Some(&promote)).await,
                StatusCode::NO_CONTENT
            );
            assert_eq!(
                status(&depot, Method::POST, &invite_kim, &alex.secret, None).await,
                StatusCode::CREATED
            );

            let hello = json!({ "body": "Race at nine?", "game": null });
            assert_eq!(
                status(&depot, Method::POST, &messages, &sam.secret, Some(&hello)).await,
                StatusCode::CREATED
            );
            let listed: Vec<GroupSummary> = body(
                depot
                    .send(client_request("/api/v1/social/groups", &alex.secret))
                    .await,
            )
            .await;
            assert_eq!(listed[0].unread, 1);
            let page: GroupMessagePage =
                body(depot.send(client_request(&messages, &alex.secret)).await).await;
            assert_eq!(page.messages[0].body, "Race at nine?");

            // The moderator cannot remove the owner; the owner cannot leave.
            let sam_id = me(&depot, &sam.secret).await.profile.person.id;
            let remove_sam = format!("{uri}/members/{sam_id}");
            assert_eq!(
                status(&depot, Method::DELETE, &remove_sam, &alex.secret, None).await,
                StatusCode::FORBIDDEN
            );
            assert_eq!(
                status(&depot, Method::DELETE, &remove_sam, &sam.secret, None).await,
                StatusCode::CONFLICT
            );

            // Handing over makes the old owner a moderator.
            let handover = json!({ "role": "owner" });
            assert_eq!(
                status(&depot, Method::PUT, &role, &sam.secret, Some(&handover)).await,
                StatusCode::NO_CONTENT
            );
            let detail: GroupDetail =
                body(depot.send(client_request(&uri, &sam.secret)).await).await;
            assert_eq!(detail.summary.my_role, Some(GroupRole::Moderator));
            assert_eq!(detail.invited.len(), 1, "Kim is still invited");
            assert_eq!(
                status(&depot, Method::DELETE, &uri, &sam.secret, None).await,
                StatusCode::FORBIDDEN
            );
            assert_eq!(
                status(&depot, Method::DELETE, &uri, &alex.secret, None).await,
                StatusCode::NO_CONTENT
            );
            assert_eq!(
                status(&depot, Method::GET, &uri, &kim.secret, None).await,
                StatusCode::NOT_FOUND
            );
        }

        #[tokio::test]
        async fn events_take_answers_and_remind_once() {
            use patina_core::groups::{GroupEvent, Rsvp};
            let Members {
                depot,
                sam,
                alex,
                kim,
            } = members().await;
            let alex_id = me(&depot, &alex.secret).await.profile.person.id;
            let created = json!({ "name": "Kart", "description": "", "banner_game_key": null });
            let group: GroupSummary = body(
                depot
                    .send(send_json(
                        Method::POST,
                        "/api/v1/social/groups",
                        &sam.secret,
                        Some(&created),
                    ))
                    .await,
            )
            .await;
            let uri = format!("/api/v1/social/groups/{}", group.id);
            depot
                .send(send_json(
                    Method::POST,
                    &format!("{uri}/invites/{alex_id}"),
                    &sam.secret,
                    None,
                ))
                .await;
            depot
                .send(send_json(
                    Method::POST,
                    &format!("{uri}/join"),
                    &alex.secret,
                    None,
                ))
                .await;

            let starts_at = crate::db::now_seconds() + 3600;
            let past = json!({ "title": "Kart night", "game": null, "starts_at": 1, "duration_minutes": 120 });
            assert_eq!(
                status(
                    &depot,
                    Method::POST,
                    &format!("{uri}/events"),
                    &sam.secret,
                    Some(&past)
                )
                .await,
                StatusCode::UNPROCESSABLE_ENTITY
            );
            let night = json!({ "title": "Kart night", "game": null, "starts_at": starts_at, "duration_minutes": 120 });
            assert_eq!(
                status(
                    &depot,
                    Method::POST,
                    &format!("{uri}/events"),
                    &kim.secret,
                    Some(&night)
                )
                .await,
                StatusCode::NOT_FOUND,
                "not a member"
            );
            let response = depot
                .send(send_json(
                    Method::POST,
                    &format!("{uri}/events"),
                    &sam.secret,
                    Some(&night),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::CREATED);
            let event: GroupEvent = body(response).await;
            assert_eq!(event.my_rsvp, Some(Rsvp::Going), "the creator is going");

            let rsvp = format!("/api/v1/social/events/{}/rsvp", event.id);
            let maybe = json!({ "rsvp": "maybe" });
            let answered: GroupEvent = body(
                depot
                    .send(send_json(Method::PUT, &rsvp, &alex.secret, Some(&maybe)))
                    .await,
            )
            .await;
            assert_eq!((answered.going.len(), answered.maybe.len()), (1, 1));
            assert!(!answered.can_edit, "Alex neither created it nor moderates");
            let edit = format!("/api/v1/social/events/{}", event.id);
            assert_eq!(
                status(&depot, Method::PUT, &edit, &alex.secret, Some(&night)).await,
                StatusCode::FORBIDDEN
            );
            let listed: Vec<GroupEvent> = body(
                depot
                    .send(client_request("/api/v1/social/events", &alex.secret))
                    .await,
            )
            .await;
            assert_eq!(listed.len(), 1);
            assert!(
                body::<Vec<GroupEvent>>(
                    depot
                        .send(client_request("/api/v1/social/events", &kim.secret))
                        .await
                )
                .await
                .is_empty()
            );

            let reminded = |depot: &Depot| {
                let pool = depot.state.pool.clone();
                async move {
                    sqlx::query_as::<_, (Option<i64>, Option<i64>)>(
                        "SELECT reminded_at, started_at FROM group_events",
                    )
                    .fetch_one(&pool)
                    .await
                    .unwrap()
                }
            };
            crate::routes::group_events::remind_at(&depot.state, starts_at - 3000)
                .await
                .unwrap();
            assert_eq!(reminded(&depot).await, (None, None), "too early");
            crate::routes::group_events::remind_at(&depot.state, starts_at - 600)
                .await
                .unwrap();
            assert_eq!(reminded(&depot).await, (Some(starts_at - 600), None));
            crate::routes::group_events::remind_at(&depot.state, starts_at + 5)
                .await
                .unwrap();
            assert_eq!(
                reminded(&depot).await,
                (Some(starts_at - 600), Some(starts_at + 5))
            );

            // Moving the event earns a new reminder.
            let later = json!({ "title": "Kart night", "game": null, "starts_at": starts_at + 7200, "duration_minutes": 120 });
            assert_eq!(
                status(&depot, Method::PUT, &edit, &sam.secret, Some(&later)).await,
                StatusCode::OK
            );
            assert_eq!(reminded(&depot).await, (None, None));
            assert_eq!(
                status(&depot, Method::DELETE, &edit, &sam.secret, None).await,
                StatusCode::NO_CONTENT
            );
        }

        #[tokio::test]
        async fn leaderboards_count_reported_progress_and_respect_privacy() {
            use patina_core::progress::Leaderboard;
            let Members {
                depot,
                sam,
                alex,
                kim,
            } = members().await;
            let report = |points: i64, count: usize| {
                let unlocked: Vec<Value> = (0..count)
                    .map(|number| {
                        json!({
                            "source": "retroachievements",
                            "api_name": format!("{number}"),
                            "title": format!("Achievement {number}"),
                            "unlocked_at": crate::db::now_seconds() - 60,
                            "points": points,
                        })
                    })
                    .collect();
                json!({ "games": [{
                    "game": { "game_key": "snes:super metroid", "title": "Super Metroid", "platform": "snes" },
                    "achievements_total": 64,
                    "unlocked": unlocked,
                    "beaten_at": null,
                }]})
            };
            assert_eq!(
                status(
                    &depot,
                    Method::PUT,
                    "/api/v1/social/progress",
                    &sam.secret,
                    Some(&report(10, 3))
                )
                .await,
                StatusCode::NO_CONTENT
            );
            // A second report merges: the same unlocks are not counted twice.
            depot
                .send(send_json(
                    Method::PUT,
                    "/api/v1/social/progress",
                    &sam.secret,
                    Some(&report(10, 3)),
                ))
                .await;
            depot
                .send(send_json(
                    Method::PUT,
                    "/api/v1/social/progress",
                    &alex.secret,
                    Some(&report(25, 2)),
                ))
                .await;
            let too_many = json!({ "games": [{
                "game": { "game_key": "snes:super metroid", "title": "Super Metroid", "platform": "snes" },
                "achievements_total": 0,
                "unlocked": [{ "source": "steam", "api_name": "A", "title": "A", "unlocked_at": 1, "points": null }],
                "beaten_at": null,
            }]});
            assert_eq!(
                status(
                    &depot,
                    Method::PUT,
                    "/api/v1/social/progress",
                    &kim.secret,
                    Some(&too_many)
                )
                .await,
                StatusCode::UNPROCESSABLE_ENTITY
            );

            let uri = "/api/v1/social/leaderboard?game_key=snes%3Asuper%20metroid&metric=retro_points&period=week";
            // Stats default to friends: Kim, a stranger, sees nobody.
            let board: Leaderboard = body(depot.send(client_request(uri, &kim.secret)).await).await;
            assert!(board.entries.is_empty());
            let community = json!({
                "profile": "community", "stats": "community", "activity": "friends",
                "played_together": "friends", "is_invisible": false,
            });
            for key in [&sam.secret, &alex.secret] {
                assert_eq!(
                    status(
                        &depot,
                        Method::PUT,
                        "/api/v1/social/privacy",
                        key,
                        Some(&community)
                    )
                    .await,
                    StatusCode::NO_CONTENT
                );
            }
            let board: Leaderboard = body(depot.send(client_request(uri, &kim.secret)).await).await;
            let values: Vec<i64> = board.entries.iter().map(|entry| entry.value).collect();
            assert_eq!(values, vec![50, 30], "Alex 2 x 25, Sam 3 x 10");
            let counted = uri.replace("retro_points", "achievements");
            let board: Leaderboard =
                body(depot.send(client_request(&counted, &kim.secret)).await).await;
            assert_eq!(board.entries[0].value, 3);

            // Hiding the game takes it off every board.
            let hidden = json!({ "game_key": "snes:super metroid", "is_hidden": true });
            depot
                .send(send_json(
                    Method::PUT,
                    "/api/v1/social/hidden-games",
                    &alex.secret,
                    Some(&hidden),
                ))
                .await;
            let board: Leaderboard = body(depot.send(client_request(uri, &kim.secret)).await).await;
            assert_eq!(board.entries.len(), 1);
        }

        #[tokio::test]
        async fn challenges_rank_inside_their_window() {
            use patina_core::challenges::{Challenge, DepotChallenge};
            let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
            let session = depot.sign_in().await;
            let sam = new_key(&depot, &session, "sam").await;
            let alex = new_key(&depot, &session, "alex").await;
            let alex_id = me(&depot, &alex.secret).await.profile.person.id;
            let created = json!({ "name": "Speed", "description": "", "banner_game_key": null });
            let group: GroupSummary = body(
                depot
                    .send(send_json(
                        Method::POST,
                        "/api/v1/social/groups",
                        &sam.secret,
                        Some(&created),
                    ))
                    .await,
            )
            .await;
            let uri = format!("/api/v1/social/groups/{}", group.id);
            depot
                .send(send_json(
                    Method::POST,
                    &format!("{uri}/invites/{alex_id}"),
                    &sam.secret,
                    None,
                ))
                .await;
            depot
                .send(send_json(
                    Method::POST,
                    &format!("{uri}/join"),
                    &alex.secret,
                    None,
                ))
                .await;
            let community = json!({
                "profile": "community", "stats": "community", "activity": "friends",
                "played_together": "friends", "is_invisible": false,
            });
            for key in [&sam.secret, &alex.secret] {
                depot
                    .send(send_json(
                        Method::PUT,
                        "/api/v1/social/privacy",
                        key,
                        Some(&community),
                    ))
                    .await;
            }

            let now = crate::db::now_seconds();
            let metroid = json!({ "game_key": "snes:super metroid", "title": "Super Metroid", "platform": "snes" });
            let challenge = json!({
                "title": "Beat Metroid this week",
                "goal": { "kind": "beat_game", "game": metroid },
                "starts_at": now - 3600,
                "ends_at": now + 7 * 86_400,
            });
            let challenges = format!("{uri}/challenges");
            assert_eq!(
                status(
                    &depot,
                    Method::POST,
                    &challenges,
                    &alex.secret,
                    Some(&challenge)
                )
                .await,
                StatusCode::FORBIDDEN,
                "members do not set challenges"
            );
            assert_eq!(
                status(
                    &depot,
                    Method::POST,
                    &challenges,
                    &sam.secret,
                    Some(&challenge)
                )
                .await,
                StatusCode::CREATED
            );
            let beaten = |at: i64| json!({ "games": [{ "game": metroid, "achievements_total": 0, "unlocked": [], "beaten_at": at }] });
            // Sam beat it before the window, Alex inside it.
            depot
                .send(send_json(
                    Method::PUT,
                    "/api/v1/social/progress",
                    &sam.secret,
                    Some(&beaten(now - 86_400)),
                ))
                .await;
            depot
                .send(send_json(
                    Method::PUT,
                    "/api/v1/social/progress",
                    &alex.secret,
                    Some(&beaten(now - 60)),
                ))
                .await;
            let listed: Vec<Challenge> = body(
                depot
                    .send(client_request("/api/v1/social/challenges", &sam.secret))
                    .await,
            )
            .await;
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].results.len(), 1);
            assert_eq!(listed[0].results[0].person.id, alex_id);
            assert_eq!(listed[0].results[0].value, now - 60);
            assert!(listed[0].can_delete);

            // The owner sets one for everyone, from the admin UI only.
            let everyone = json!({
                "title": "Play the most",
                "goal": { "kind": "most_playtime", "game": null },
                "starts_at": now,
                "ends_at": now + 86_400,
            });
            let response = depot
                .send(admin_request(
                    Method::POST,
                    "/api/v1/admin/challenges",
                    &session,
                    Some(&everyone),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::CREATED);
            let owned: Vec<DepotChallenge> = body(
                depot
                    .send(admin_request(
                        Method::GET,
                        "/api/v1/admin/challenges",
                        &session,
                        None,
                    ))
                    .await,
            )
            .await;
            let listed: Vec<Challenge> = body(
                depot
                    .send(client_request("/api/v1/social/challenges", &alex.secret))
                    .await,
            )
            .await;
            assert_eq!(listed.len(), 2);
            let depot_wide = listed
                .iter()
                .find(|challenge| challenge.group_id.is_none())
                .unwrap();
            assert!(!depot_wide.can_delete);
            let remove = format!("/api/v1/social/challenges/{}", owned[0].id);
            assert_eq!(
                status(&depot, Method::DELETE, &remove, &sam.secret, None).await,
                StatusCode::FORBIDDEN
            );
            let response = depot
                .send(admin_request(
                    Method::DELETE,
                    &format!("/api/v1/admin/challenges/{}", owned[0].id),
                    &session,
                    None,
                ))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
        }

        #[tokio::test]
        async fn public_pages_show_only_community_sections() {
            use patina_core::social::{PublicLink, PublicLinkStatus};
            let Members { depot, sam, .. } = members().await;
            let page = |path: String| {
                Request::builder()
                    .uri(path)
                    .header(header::ACCEPT_LANGUAGE, "fr-FR,fr;q=0.9")
                    .body(Body::empty())
                    .unwrap()
            };
            let status: PublicLinkStatus = body(
                depot
                    .send(client_request("/api/v1/social/public-link", &sam.secret))
                    .await,
            )
            .await;
            assert!(!status.is_on, "off by default");

            let update =
                json!({ "status_message": "<script>alert(1)</script>", "bio": "Retro fan" });
            depot
                .send(send_json(
                    Method::PUT,
                    "/api/v1/social/me",
                    &sam.secret,
                    Some(&update),
                ))
                .await;
            let privacy = json!({
                "profile": "community", "stats": "friends", "activity": "community",
                "played_together": "community", "is_invisible": false,
            });
            depot
                .send(send_json(
                    Method::PUT,
                    "/api/v1/social/privacy",
                    &sam.secret,
                    Some(&privacy),
                ))
                .await;
            let link: PublicLink = body(
                depot
                    .send(send_json(
                        Method::PUT,
                        "/api/v1/social/public-link",
                        &sam.secret,
                        None,
                    ))
                    .await,
            )
            .await;
            assert!(link.path.starts_with("/p/") && link.path.len() == 3 + 64);

            let response = depot.send(page(link.path.clone())).await;
            assert_eq!(response.status(), StatusCode::OK);
            assert!(response.headers().get(header::SET_COOKIE).is_none());
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
            let html = String::from_utf8(
                axum::body::to_bytes(response.into_body(), usize::MAX)
                    .await
                    .unwrap()
                    .to_vec(),
            )
            .unwrap();
            assert!(html.contains("Retro fan"));
            assert!(html.contains("&lt;script&gt;"), "escaped");
            assert!(!html.contains("<script>"));
            assert!(!html.contains("Statistiques"), "stats are for friends only");
            assert!(html.contains("lang=\"fr\""));

            // A new link ends the old one; turning it off ends both.
            let again: PublicLink = body(
                depot
                    .send(send_json(
                        Method::PUT,
                        "/api/v1/social/public-link",
                        &sam.secret,
                        None,
                    ))
                    .await,
            )
            .await;
            assert_eq!(
                depot.send(page(link.path)).await.status(),
                StatusCode::NOT_FOUND
            );
            assert_eq!(
                depot.send(page(again.path.clone())).await.status(),
                StatusCode::OK
            );
            depot
                .send(send_json(
                    Method::DELETE,
                    "/api/v1/social/public-link",
                    &sam.secret,
                    None,
                ))
                .await;
            assert_eq!(
                depot.send(page(again.path)).await.status(),
                StatusCode::NOT_FOUND
            );
            assert_eq!(
                depot.send(page("/p/nope".to_owned())).await.status(),
                StatusCode::NOT_FOUND
            );
            let css = depot.send(page("/p/style.css".to_owned())).await;
            assert_eq!(css.status(), StatusCode::OK);
        }

        #[tokio::test]
        async fn the_banner_comes_from_the_group_games() {
            let Members { depot, sam, .. } = members().await;
            let created = json!({ "name": "Retro", "description": "", "banner_game_key": null });
            let group: GroupSummary = body(
                depot
                    .send(send_json(
                        Method::POST,
                        "/api/v1/social/groups",
                        &sam.secret,
                        Some(&created),
                    ))
                    .await,
            )
            .await;
            let uri = format!("/api/v1/social/groups/{}", group.id);
            let banner = json!({ "name": "Retro", "description": "", "banner_game_key": "snes:super metroid" });
            assert_eq!(
                status(&depot, Method::PUT, &uri, &sam.secret, Some(&banner)).await,
                StatusCode::UNPROCESSABLE_ENTITY
            );
            let game = json!({
                "game": { "game_key": "snes:super metroid", "title": "Super Metroid", "platform": "snes" },
                "is_added": true,
            });
            assert_eq!(
                status(
                    &depot,
                    Method::PUT,
                    &format!("{uri}/games"),
                    &sam.secret,
                    Some(&game)
                )
                .await,
                StatusCode::NO_CONTENT
            );
            assert_eq!(
                status(&depot, Method::PUT, &uri, &sam.secret, Some(&banner)).await,
                StatusCode::OK
            );
            let detail: GroupDetail =
                body(depot.send(client_request(&uri, &sam.secret)).await).await;
            assert_eq!(detail.summary.banner.unwrap().title, "Super Metroid");
            assert_eq!(detail.games.len(), 1);
        }
    }
}

mod discord {
    use axum::routing::{get, post};
    use patina_core::discord::{DiscordAdmin, DiscordKey, DiscordLoginInfo};

    use super::*;
    use crate::auth::secrets::sha256_hex;
    use crate::config::{DiscordConfig, Secret};

    const DISCORD_ID: &str = "80351110224678912";

    /// Discord's token and account endpoints, answering for one account.
    async fn fake_discord() -> String {
        let app = Router::new()
            .route(
                "/oauth2/token",
                post(|| async {
                    axum::Json(json!({ "access_token": "fake-token", "token_type": "Bearer" }))
                }),
            )
            .route(
                "/users/@me",
                get(|| async {
                    axum::Json(
                        json!({ "id": DISCORD_ID, "username": "sam", "global_name": "Sam D" }),
                    )
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        format!("http://{address}")
    }

    async fn depot() -> Depot {
        let mut config = DiscordConfig::new("1234567890".to_owned(), Secret::new("fake-secret"));
        config.api_url = fake_discord().await;
        Depot::build(AccessMode::Lan, Vec::new(), Some(config))
            .await
            .with_owner()
            .await
    }

    fn location(response: &Response<Body>) -> String {
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        response.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .to_owned()
    }

    fn query_value(url: &str, name: &str) -> Option<String> {
        url.split_once('?')?
            .1
            .split('&')
            .find_map(|pair| pair.strip_prefix(&format!("{name}=")))
            .map(str::to_owned)
    }

    fn get_request(uri: &str) -> Request<Body> {
        Request::get(uri).body(Body::empty()).unwrap()
    }

    /// Starts a sign-in and comes back from Discord; returns the launcher link.
    async fn sign_in(depot: &Depot, verifier: &str) -> (String, String) {
        let start = format!(
            "/api/v1/auth/discord/start?challenge={}&label=Steam%20Deck",
            sha256_hex(verifier)
        );
        let to_discord = location(&depot.send(get_request(&start)).await);
        assert!(to_discord.starts_with("https://discord.com/oauth2/authorize?"));
        assert!(!to_discord.contains(verifier));
        let login_state = query_value(&to_discord, "state").unwrap();
        let callback =
            format!("/api/v1/auth/discord/callback?state={login_state}&code=from-discord");
        (
            location(&depot.send(get_request(&callback)).await),
            callback,
        )
    }

    async fn trade(depot: &Depot, code: &str, verifier: &str) -> Response<Body> {
        depot
            .send(json_request(
                Method::POST,
                "/api/v1/auth/discord/exchange",
                &json!({ "code": code, "verifier": verifier }),
            ))
            .await
    }

    #[tokio::test]
    async fn the_redirect_address_opened_by_hand_explains_itself() {
        let depot = depot().await;
        for (language, title) in [
            ("en", "This address is for Discord"),
            ("fr", "Cette adresse est pour Discord"),
        ] {
            let request = Request::get("/api/v1/auth/discord/callback")
                .header(header::ACCEPT_LANGUAGE, language)
                .body(Body::empty())
                .unwrap();
            let response = depot.send(request).await;
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
            let page = String::from_utf8(bytes.to_vec()).unwrap();
            assert!(page.contains(title), "{page}");
            assert!(!page.contains("discord-page-"), "a text is missing: {page}");
        }
        // An answer from Discord that is not valid still ends in Patina.
        let odd = get_request("/api/v1/auth/discord/callback?code=from-discord");
        assert!(location(&depot.send(odd).await).contains("status=expired"));
    }

    #[tokio::test]
    async fn the_owner_picks_the_bot_channels() {
        use patina_core::discord::DiscordBotStatus;
        let depot = depot().await;
        let session = depot.sign_in().await;
        let read = || async {
            let status: DiscordBotStatus = body(
                depot
                    .send(admin_request(
                        Method::GET,
                        "/api/v1/admin/discord/bot",
                        &session,
                        None,
                    ))
                    .await,
            )
            .await;
            status
        };
        let status = read().await;
        assert!(!status.is_configured && !status.is_connected);
        assert!(status.settings.new_games_channel.is_none());

        let bad = json!({ "language": "fr", "new_games_channel": "#general" });
        let response = depot
            .send(admin_request(
                Method::PUT,
                "/api/v1/admin/discord/bot",
                &session,
                Some(&bad),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let good = json!({ "language": "fr", "new_games_channel": " 1093847562938475610 ", "recaps_channel": "" });
        let response = depot
            .send(admin_request(
                Method::PUT,
                "/api/v1/admin/discord/bot",
                &session,
                Some(&good),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let status = read().await;
        assert_eq!(
            status.settings.new_games_channel.as_deref(),
            Some("1093847562938475610")
        );
        assert!(status.settings.recaps_channel.is_none());

        // Clients never reach it.
        let response = depot.send(get_request("/api/v1/admin/discord/bot")).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_discord_account_the_owner_let_in_gets_a_key() {
        let depot = depot().await;
        let session = depot.sign_in().await;
        let info: DiscordLoginInfo =
            body(depot.send(get_request("/api/v1/auth/discord")).await).await;
        assert!(info.is_available);

        let verifier = "a1".repeat(32);
        let (back, _) = sign_in(&depot, &verifier).await;
        assert!(back.starts_with(
            "patina://depot/login?url=https%3A%2F%2Fdepot.test%3A8787&status=pending"
        ));
        let admin: DiscordAdmin = body(
            depot
                .send(admin_request(
                    Method::GET,
                    "/api/v1/admin/discord",
                    &session,
                    None,
                ))
                .await,
        )
        .await;
        assert_eq!(admin.requests.len(), 1);
        assert_eq!(admin.requests[0].discord_name, "Sam D");
        let response = depot
            .send(admin_request(
                Method::POST,
                &format!(
                    "/api/v1/admin/discord/requests/{}/approve",
                    admin.requests[0].id
                ),
                &session,
                Some(&json!({ "user_id": null, "username": "sam-d" })),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        let (back, callback) = sign_in(&depot, &verifier).await;
        assert_eq!(query_value(&back, "status").as_deref(), Some("signed_in"));
        let code = query_value(&back, "code").unwrap();
        let replay = location(&depot.send(get_request(&callback)).await);
        assert_eq!(query_value(&replay, "status").as_deref(), Some("expired"));

        let wrong = trade(&depot, &code, &"b2".repeat(32)).await;
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
        let after_wrong = trade(&depot, &code, &verifier).await;
        assert_eq!(
            after_wrong.status(),
            StatusCode::UNAUTHORIZED,
            "one try per code"
        );

        let (back, _) = sign_in(&depot, &verifier).await;
        let code = query_value(&back, "code").unwrap();
        let response = trade(&depot, &code, &verifier).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let key: DiscordKey = body(response).await;
        let me: MeResponse = body(depot.send(client_request("/api/v1/me", &key.key)).await).await;
        assert_eq!(me.username, "sam-d");
        assert_eq!(
            trade(&depot, &code, &verifier).await.status(),
            StatusCode::UNAUTHORIZED
        );

        let users: Vec<DepotUser> = body(
            depot
                .send(admin_request(
                    Method::GET,
                    "/api/v1/admin/users",
                    &session,
                    None,
                ))
                .await,
        )
        .await;
        let sam = users.iter().find(|user| user.username == "sam-d").unwrap();
        assert_eq!(sam.discord_name.as_deref(), Some("Sam D"));
        assert_eq!(sam.keys[0].label, "Steam Deck");
    }

    #[tokio::test]
    async fn a_depot_without_discord_offers_no_sign_in() {
        let depot = Depot::new(AccessMode::Lan).await;
        let info: DiscordLoginInfo =
            body(depot.send(get_request("/api/v1/auth/discord")).await).await;
        assert!(!info.is_available);
        let start = format!(
            "/api/v1/auth/discord/start?challenge={}&label=Deck",
            "a1".repeat(32)
        );
        assert_eq!(
            depot.send(get_request(&start)).await.status(),
            StatusCode::NOT_FOUND
        );
    }
}

mod storage {
    use patina_core::api::{QuotaPeriod, StorageReport};

    use super::*;

    async fn sam_key_id(library: &Library) -> i64 {
        let users: Vec<DepotUser> = body(
            library
                .depot
                .send(admin_request(
                    Method::GET,
                    "/api/v1/admin/users",
                    &library.session,
                    None,
                ))
                .await,
        )
        .await;
        users[0].keys[0].id
    }

    async fn set_quota(library: &Library, key_id: i64, quota: Value) -> Response<Body> {
        library
            .depot
            .send(admin_request(
                Method::PUT,
                &format!("/api/v1/admin/keys/{key_id}/quota"),
                &library.session,
                Some(&json!({ "quota": quota })),
            ))
            .await
    }

    #[tokio::test]
    async fn a_used_up_allowance_stops_new_downloads() {
        let library = library().await;
        let game_id = library.publish_pc_game().await;
        let key_id = sam_key_id(&library).await;
        let small = set_quota(&library, key_id, json!({ "bytes": 10, "period": "day" })).await;
        assert_eq!(small.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let quota = json!({ "bytes": patina_core::api::MIN_QUOTA_BYTES, "period": "day" });
        assert_eq!(
            set_quota(&library, key_id, quota).await.status(),
            StatusCode::NO_CONTENT
        );

        let download = || {
            library
                .depot
                .send(file_request(&game_id, "data/level1.pak", &library.key))
        };
        assert_eq!(download().await.status(), StatusCode::OK);
        // Someone downloaded a lot on this key an hour ago.
        let an_hour_ago = crate::db::now_seconds() - 3600;
        sqlx::query("INSERT INTO downloads (key_id, bytes, requested_at) VALUES (?, ?, ?)")
            .bind(key_id)
            .bind(2 * patina_core::api::MIN_QUOTA_BYTES)
            .bind(an_hour_ago)
            .execute(&library.depot.state.pool)
            .await
            .unwrap();
        let refused = download().await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        assert_eq!(error_code(refused).await, ApiErrorCode::QuotaReached);
        let me: MeResponse = body(
            library
                .depot
                .send(client_request("/api/v1/me", &library.key))
                .await,
        )
        .await;
        let usage = me.quota.unwrap();
        assert_eq!(usage.quota.period, QuotaPeriod::Day);
        assert_eq!(
            usage.used_bytes,
            2 * patina_core::api::MIN_QUOTA_BYTES + 4096
        );

        // A monthly allowance counts the same downloads; a larger one lets them through.
        let larger = json!({ "bytes": 1_i64 << 30, "period": "month" });
        assert_eq!(
            set_quota(&library, key_id, larger).await.status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(download().await.status(), StatusCode::OK);
        assert_eq!(
            set_quota(&library, key_id, Value::Null).await.status(),
            StatusCode::NO_CONTENT
        );
        let me: MeResponse = body(
            library
                .depot
                .send(client_request("/api/v1/me", &library.key))
                .await,
        )
        .await;
        assert!(me.quota.is_none());
    }

    #[tokio::test]
    async fn large_files_get_chunks_for_delta_updates() {
        let storage = tempfile::tempdir().unwrap();
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let rom: Vec<u8> = (0..9 * 1024 * 1024)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state.to_le_bytes()[0]
            })
            .collect();
        let full = storage.path().join("gba/gba/Big Demo.gba");
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(&full, &rom).unwrap();
        let depot = Depot::with_storage(AccessMode::Lan, vec![storage.path().to_path_buf()])
            .await
            .with_owner()
            .await;
        let session = depot.sign_in().await;
        let key = new_key(&depot, &session, "sam").await.secret;
        assert!(crate::library::scan(&depot.state).await);
        crate::library::hash_pending(&depot.state).await;
        let games: Vec<patina_core::api::AdminGame> = body(
            depot
                .send(admin_request(
                    Method::GET,
                    "/api/v1/admin/games",
                    &session,
                    None,
                ))
                .await,
        )
        .await;
        let game_id = games[0].id.clone();
        let response = depot
            .send(admin_request(
                Method::PATCH,
                &format!("/api/v1/admin/games/{game_id}"),
                &session,
                Some(&json!({ "status": "ready" })),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::OK);

        let uri = format!("/api/v1/games/{game_id}/chunks?path=Big%20Demo.gba");
        let response = depot.send(client_request(&uri, &key)).await;
        assert_eq!(response.status(), StatusCode::OK);
        let chunks: patina_core::chunks::FileChunks = body(response).await;
        assert_eq!(chunks.blake3, blake3::hash(&rom).to_hex().to_string());
        let total: u64 = chunks
            .chunks
            .iter()
            .map(|chunk| u64::from(chunk.length))
            .sum();
        assert_eq!(total, rom.len() as u64);
        assert!(chunks.chunks.len() > 2);
        let expected = patina_core::chunks::chunk_reader(rom.as_slice()).unwrap();
        assert_eq!(
            chunks.chunks[0].blake3,
            patina_core::chunks::FileChunk::from(&expected.chunks[0]).blake3
        );

        let missing = format!("/api/v1/games/{game_id}/chunks?path=other.gba");
        assert_eq!(
            depot.send(client_request(&missing, &key)).await.status(),
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn identical_files_show_as_duplicates() {
        let storage = tempfile::tempdir().unwrap();
        let rom = vec![3_u8; 1024 * 1024];
        for name in ["gba/gba/Demo.gba", "gba/gba/Demo (copy).gba"] {
            let full = storage.path().join(name);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, &rom).unwrap();
        }
        let depot = Depot::with_storage(AccessMode::Lan, vec![storage.path().to_path_buf()])
            .await
            .with_owner()
            .await;
        let session = depot.sign_in().await;
        assert!(crate::library::scan(&depot.state).await);
        crate::library::hash_pending(&depot.state).await;

        let report: StorageReport = body(
            depot
                .send(admin_request(
                    Method::GET,
                    "/api/v1/admin/storage",
                    &session,
                    None,
                ))
                .await,
        )
        .await;
        assert_eq!(report.duplicates.len(), 1);
        assert_eq!(report.duplicates[0].copies.len(), 2);
        assert_eq!(report.duplicate_bytes, 1024 * 1024);
        assert_eq!(report.paths.len(), 1);
        assert_eq!(report.paths[0].game_count, 2);
        assert_eq!(report.paths[0].game_bytes, 2 * 1024 * 1024);
        assert_eq!(report.platforms[0].game_count, 2);
        assert_eq!(report.games.len(), 2);
    }
}

mod remote_installs {
    use super::*;
    use patina_core::remote::{Device, RemoteInstall, RemoteInstallState};

    fn send(method: Method, uri: &str, key: &str, value: Option<&Value>) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {key}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(value.map_or_else(Body::empty, |value| Body::from(value.to_string())))
            .unwrap()
    }

    /// A second key for Sam, as a phone gets.
    async fn phone_key(library: &Library) -> String {
        let users: Vec<DepotUser> = body(
            library
                .depot
                .send(admin_request(
                    Method::GET,
                    "/api/v1/admin/users",
                    &library.session,
                    None,
                ))
                .await,
        )
        .await;
        let sam = users.iter().find(|user| user.username == "sam").unwrap();
        let response = library
            .depot
            .send(admin_request(
                Method::POST,
                &format!("/api/v1/admin/users/{}/keys", sam.id),
                &library.session,
                Some(&json!({ "label": "Phone" })),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        body::<CreatedKey>(response).await.secret
    }

    #[tokio::test]
    async fn a_phone_wakes_only_its_own_pc_when_the_depot_allows_it() {
        let mut library = library().await;
        let phone = phone_key(&library).await;
        let pc = library.key.clone();
        let stranger = new_key(&library.depot, &library.session, "kim")
            .await
            .secret;
        let report = json!({
            "name": "Living room PC",
            "platform": "linux",
            "drives": [],
            "mac_addresses": ["0a:1b:2c:3d:4e:5f"]
        });
        let response = library
            .depot
            .send(send(Method::PUT, "/api/v1/devices/me", &pc, Some(&report)))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let devices: Vec<Device> = body(
            library
                .depot
                .send(client_request("/api/v1/devices", &phone))
                .await,
        )
        .await;
        assert!(!devices[0].can_wake, "off until the owner turns it on");
        let uri = format!("/api/v1/devices/{}/wake", devices[0].key_id);
        let off = library
            .depot
            .send(send(Method::POST, &uri, &phone, None))
            .await;
        assert_eq!(off.status(), StatusCode::CONFLICT);

        let mut config = library.depot.state.config.clone();
        config.wake_on_lan = Some(std::net::Ipv4Addr::LOCALHOST);
        library.depot.state = AppState::new(
            library.depot.state.pool.clone(),
            config,
            AccessMode::Lan,
            Some(FINGERPRINT.to_owned()),
        );
        let devices: Vec<Device> = body(
            library
                .depot
                .send(client_request("/api/v1/devices", &phone))
                .await,
        )
        .await;
        assert!(devices[0].can_wake);
        let woken = library
            .depot
            .send(send(Method::POST, &uri, &phone, None))
            .await;
        assert_eq!(woken.status(), StatusCode::ACCEPTED);
        let refused = library
            .depot
            .send(send(Method::POST, &uri, &stranger, None))
            .await;
        assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_phone_queues_an_install_on_its_own_pc_only() {
        let library = library().await;
        let game_id = library.publish_pc_game().await;
        let phone = phone_key(&library).await;
        let pc = &library.key;
        let stranger = new_key(&library.depot, &library.session, "kim")
            .await
            .secret;

        let report = json!({
            "name": "Living room PC",
            "platform": "windows",
            "drives": [{ "id": "d1", "label": "Games (D:)", "free_bytes": 1_000_000 }]
        });
        let response = library
            .depot
            .send(send(Method::PUT, "/api/v1/devices/me", pc, Some(&report)))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        let devices: Vec<Device> = body(
            library
                .depot
                .send(client_request("/api/v1/devices", &phone))
                .await,
        )
        .await;
        assert_eq!(devices.len(), 1);
        assert!(!devices[0].is_this_device);
        let strangers: Vec<Device> = body(
            library
                .depot
                .send(client_request("/api/v1/devices", &stranger))
                .await,
        )
        .await;
        assert!(strangers.is_empty(), "nobody sees another person's PCs");

        let request =
            json!({ "device_key_id": devices[0].key_id, "game_id": game_id, "drive_id": "d1" });
        let response = library
            .depot
            .send(send(
                Method::POST,
                "/api/v1/remote-installs",
                &stranger,
                Some(&request),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let response = library
            .depot
            .send(send(
                Method::POST,
                "/api/v1/remote-installs",
                &phone,
                Some(&request),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let install: RemoteInstall = body(response).await;
        assert_eq!(install.state, RemoteInstallState::Queued);
        assert_eq!(install.game_title, "Patina Quest");
        let response = library
            .depot
            .send(send(
                Method::POST,
                "/api/v1/remote-installs",
                &phone,
                Some(&request),
            ))
            .await;
        assert_eq!(
            response.status(),
            StatusCode::CONFLICT,
            "one install per game and PC"
        );

        let queue: Vec<RemoteInstall> = body(
            library
                .depot
                .send(client_request("/api/v1/remote-installs/queue", pc))
                .await,
        )
        .await;
        assert_eq!(queue.len(), 1);
        let uri = format!("/api/v1/remote-installs/{}", install.id);
        let progress = |state: &str, done: i64| json!({ "state": state, "progress_bytes": done, "total_bytes": install.total_bytes, "error": null });
        let response = library
            .depot
            .send(send(
                Method::PUT,
                &uri,
                &phone,
                Some(&progress("downloading", 1)),
            ))
            .await;
        assert_eq!(
            response.status(),
            StatusCode::FORBIDDEN,
            "only the PC reports progress"
        );
        let response = library
            .depot
            .send(send(
                Method::PUT,
                &uri,
                pc,
                Some(&progress("downloading", 1)),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let response = library
            .depot
            .send(send(
                Method::PUT,
                &uri,
                pc,
                Some(&progress("installed", install.total_bytes)),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let response = library
            .depot
            .send(send(
                Method::PUT,
                &uri,
                pc,
                Some(&progress("downloading", 1)),
            ))
            .await;
        assert_eq!(
            response.status(),
            StatusCode::CONFLICT,
            "an ended install stays ended"
        );

        let listed: Vec<RemoteInstall> = body(
            library
                .depot
                .send(client_request("/api/v1/remote-installs", &phone))
                .await,
        )
        .await;
        assert_eq!(listed[0].state, RemoteInstallState::Installed);
        assert_eq!(listed[0].device_name, "Living room PC");
        let response = library
            .depot
            .send(send(Method::DELETE, &uri, &stranger, None))
            .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let response = library
            .depot
            .send(send(Method::DELETE, &uri, &phone, None))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let queue: Vec<RemoteInstall> = body(
            library
                .depot
                .send(client_request("/api/v1/remote-installs/queue", pc))
                .await,
        )
        .await;
        assert!(queue.is_empty());
    }
}

mod emulator_data {
    use super::*;
    use patina_core::emulator_data::{EmulatorConfig, SHADER_CACHE_CHECKSUM_HEADER, ShaderCache};

    const TITLE: &str = "0100F2C0115B6000";
    const SHARED_UPLOAD_LIMIT: u64 = 64;

    fn blake3_hex(bytes: &[u8]) -> String {
        blake3::hash(bytes).to_hex().to_string()
    }

    fn upload(key: &str, bytes: &[u8], version: &str, gpu: Option<(&str, &str)>) -> Request<Body> {
        let mut uri = format!(
            "/api/v1/shader-caches?emulator_id=eden&emulator_version={version}&serial={TITLE}"
        );
        if let Some((vendor, driver)) = gpu {
            uri.push_str(&format!("&gpu_vendor={vendor}&gpu_driver={driver}"));
        }
        Request::post(uri)
            .header(header::AUTHORIZATION, format!("Bearer {key}"))
            .header(SHADER_CACHE_CHECKSUM_HEADER, blake3_hex(bytes))
            .header(header::CONTENT_LENGTH, bytes.len())
            .body(Body::from(bytes.to_vec()))
            .unwrap()
    }

    fn list_uri(version: &str, vendor: &str, driver: &str) -> String {
        format!(
            "/api/v1/shader-caches?emulator_id=eden&emulator_version={version}&serial={TITLE}&gpu_vendor={vendor}&gpu_driver={driver}"
        )
    }

    async fn depot_with_limit(limit: Option<u64>) -> (Depot, String, String) {
        let mut depot = Depot::new(AccessMode::Lan).await;
        let mut config = depot.state.config.clone();
        config.shared_upload_bytes = limit;
        depot.state = AppState::new(
            depot.state.pool.clone(),
            config,
            AccessMode::Lan,
            Some(FINGERPRINT.to_owned()),
        );
        let depot = depot.with_owner().await;
        let session = depot.sign_in().await;
        let alex = new_key(&depot, &session, "alex").await.secret;
        let sam = new_key(&depot, &session, "sam").await.secret;
        (depot, alex, sam)
    }

    #[tokio::test]
    async fn caches_larger_than_a_json_body_are_accepted() {
        let (depot, alex, _) = depot_with_limit(None).await;
        let cache = vec![7_u8; 200 * 1024];
        let response = depot.send(upload(&alex, &cache, "0.0.4", None)).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let shared: ShaderCache = body(response).await;
        assert_eq!(shared.size_bytes, 200 * 1024);
    }

    #[tokio::test]
    async fn caches_are_offered_only_for_the_same_version_and_gpu_family() {
        let (depot, alex, sam) = depot_with_limit(None).await;
        let portable = b"transferable shader cache".to_vec();
        let pipelines = b"amdgpu pipeline cache".to_vec();

        let response = depot.send(upload(&alex, &portable, "0.0.4", None)).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let shared: ShaderCache = body(response).await;
        assert!(shared.gpu.is_none());
        assert_eq!(shared.blake3, blake3_hex(&portable));
        let response = depot
            .send(upload(&alex, &pipelines, "0.0.4", Some(("amd", "amdgpu"))))
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let again = depot.send(upload(&alex, &portable, "0.0.4", None)).await;
        assert_eq!(again.status(), StatusCode::CONFLICT, "kept once per person");

        let on_amd: Vec<ShaderCache> = body(
            depot
                .send(client_request(&list_uri("0.0.4", "amd", "amdgpu"), &sam))
                .await,
        )
        .await;
        assert_eq!(on_amd.len(), 2);
        assert!(on_amd.iter().all(|cache| !cache.is_mine));
        let on_nvidia: Vec<ShaderCache> = body(
            depot
                .send(client_request(&list_uri("0.0.4", "nvidia", "nvidia"), &sam))
                .await,
        )
        .await;
        assert_eq!(
            on_nvidia,
            vec![on_amd[1].clone()],
            "only the portable cache"
        );
        let other_version: Vec<ShaderCache> = body(
            depot
                .send(client_request(&list_uri("0.0.5", "amd", "amdgpu"), &sam))
                .await,
        )
        .await;
        assert!(other_version.is_empty());

        let file = depot
            .send(client_request(
                &format!("/api/v1/shader-caches/{}/file", shared.id),
                &sam,
            ))
            .await;
        assert_eq!(file.status(), StatusCode::OK);
        assert_eq!(
            file.headers().get(SHADER_CACHE_CHECKSUM_HEADER).unwrap(),
            blake3_hex(&portable).as_str()
        );
        let bytes = to_bytes(file.into_body(), MAX_TEST_BODY_BYTES)
            .await
            .unwrap();
        assert_eq!(bytes.as_ref(), portable.as_slice());

        let uri = format!("/api/v1/shader-caches/{}", shared.id);
        let refused = depot
            .send(client_json(Method::DELETE, &uri, &sam, None))
            .await;
        assert_eq!(
            refused.status(),
            StatusCode::NOT_FOUND,
            "only the uploader removes it"
        );
        let removed = depot
            .send(client_json(Method::DELETE, &uri, &alex, None))
            .await;
        assert_eq!(removed.status(), StatusCode::NO_CONTENT);
        let gone = depot
            .send(client_request(&format!("{uri}/file"), &sam))
            .await;
        assert_eq!(gone.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn uploads_are_checked_and_stop_at_the_allowance() {
        let (depot, alex, _) = depot_with_limit(Some(SHARED_UPLOAD_LIMIT)).await;
        let mut wrong = upload(&alex, b"cache", "0.0.4", None);
        wrong.headers_mut().insert(
            SHADER_CACHE_CHECKSUM_HEADER,
            header::HeaderValue::from_str(&blake3_hex(b"other")).unwrap(),
        );
        let response = depot.send(wrong).await;
        assert_eq!(error_code(response).await, ApiErrorCode::InvalidInput);
        let half_gpu = depot
            .send(upload(&alex, b"cache", "0.0.4", Some(("amd", "AMD%20GPU"))))
            .await;
        assert_eq!(error_code(half_gpu).await, ApiErrorCode::InvalidInput);
        let escape = Request::post(format!(
            "/api/v1/shader-caches?emulator_id=eden&emulator_version=..%2F..&serial={TITLE}"
        ))
        .header(header::AUTHORIZATION, format!("Bearer {alex}"))
        .header(SHADER_CACHE_CHECKSUM_HEADER, blake3_hex(b"cache"))
        .body(Body::from("cache"))
        .unwrap();
        assert_eq!(
            error_code(depot.send(escape).await).await,
            ApiErrorCode::InvalidInput
        );

        let small = vec![1_u8; 40];
        let response = depot.send(upload(&alex, &small, "0.0.4", None)).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let over = vec![2_u8; 40];
        let response = depot.send(upload(&alex, &over, "0.0.4", None)).await;
        assert_eq!(
            error_code(response).await,
            ApiErrorCode::SharingAllowanceReached
        );
    }

    #[tokio::test]
    async fn settings_are_shared_rated_and_changed_only_by_their_author() {
        let (depot, alex, sam) = depot_with_limit(None).await;
        let settings = json!({
            "emulator_id": "eden",
            "serial": TITLE,
            "title": "Steady 30",
            "notes": "Docked look on the Deck",
            "variants": [
                { "preset": null, "settings": [{ "section": "Renderer", "key": "resolution_setup", "value": "3" }] },
                { "preset": "steam_deck", "settings": [{ "section": "Renderer", "key": "resolution_setup", "value": "1" }] }
            ]
        });
        let response = depot
            .send(client_json(
                Method::POST,
                "/api/v1/emulator-configs",
                &alex,
                Some(&settings),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let created: EmulatorConfig = body(response).await;
        assert_eq!(created.variants.len(), 2);

        let mut injected = settings.clone();
        injected["variants"][0]["settings"][0]["value"] = json!("3\n[Core]\nexec=1");
        let response = depot
            .send(client_json(
                Method::POST,
                "/api/v1/emulator-configs",
                &alex,
                Some(&injected),
            ))
            .await;
        assert_eq!(error_code(response).await, ApiErrorCode::InvalidInput);

        let uri = format!("/api/v1/emulator-configs/{}", created.id);
        let rated: EmulatorConfig = body(
            depot
                .send(client_json(
                    Method::PUT,
                    &format!("{uri}/rating"),
                    &sam,
                    Some(&json!({ "is_positive": true })),
                ))
                .await,
        )
        .await;
        assert_eq!((rated.positive, rated.my_rating), (1, Some(true)));
        assert!(!rated.is_mine);

        let listed: Vec<EmulatorConfig> = body(
            depot
                .send(client_request(
                    &format!("/api/v1/emulator-configs?emulator_id=eden&serial={TITLE}"),
                    &sam,
                ))
                .await,
        )
        .await;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].positive, 1);

        let mut renamed = settings.clone();
        renamed["title"] = json!("Mine now");
        let refused = depot
            .send(client_json(Method::PUT, &uri, &sam, Some(&renamed)))
            .await;
        assert_eq!(refused.status(), StatusCode::NOT_FOUND);
        let updated: EmulatorConfig = body(
            depot
                .send(client_json(Method::PUT, &uri, &alex, Some(&renamed)))
                .await,
        )
        .await;
        assert_eq!(updated.title, "Mine now");
        let removed = depot
            .send(client_json(Method::DELETE, &uri, &sam, None))
            .await;
        assert_eq!(removed.status(), StatusCode::NOT_FOUND);
        let removed = depot
            .send(client_json(Method::DELETE, &uri, &alex, None))
            .await;
        assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    }
}

mod controller_layouts {
    use super::*;
    use patina_core::controller::SharedLayout;

    const URI: &str = "/api/v1/controller-layouts";

    fn layout(title: &str) -> Value {
        json!({
            "game_key": "pc:hollow knight",
            "family": "play_station",
            "title": title,
            "notes": "",
            "layout": { "sets": [
                { "name": "Play", "gyro": { "mode": "off", "sensitivity": 100, "hold": null, "is_inverted_y": false },
                  "bindings": [{ "from": "back", "to": { "kind": "keys", "keys": ["escape"] } }] }
            ] }
        })
    }

    #[tokio::test]
    async fn layouts_are_checked_shared_and_rated() {
        let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
        let session = depot.sign_in().await;
        let alex = new_key(&depot, &session, "alex").await.secret;
        let sam = new_key(&depot, &session, "sam").await.secret;

        let response = depot
            .send(client_json(
                Method::POST,
                URI,
                &alex,
                Some(&layout("Menus on Select")),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let created: SharedLayout = body(response).await;

        let mut unknown_key = layout("Bad");
        unknown_key["layout"]["sets"][0]["bindings"][0]["to"]["keys"] = json!(["super"]);
        let response = depot
            .send(client_json(Method::POST, URI, &alex, Some(&unknown_key)))
            .await;
        assert_eq!(error_code(response).await, ApiErrorCode::InvalidInput);

        let item = format!("{URI}/{}", created.id);
        let rated: SharedLayout = body(
            depot
                .send(client_json(
                    Method::PUT,
                    &format!("{item}/rating"),
                    &sam,
                    Some(&json!({ "is_positive": false })),
                ))
                .await,
        )
        .await;
        assert_eq!((rated.negative, rated.my_rating), (1, Some(false)));

        let listed: Vec<SharedLayout> = body(
            depot
                .send(client_request(
                    &format!("{URI}?game_key=pc%3Ahollow%20knight&family=play_station"),
                    &sam,
                ))
                .await,
        )
        .await;
        assert_eq!(listed.len(), 1);
        let other_family: Vec<SharedLayout> = body(
            depot
                .send(client_request(
                    &format!("{URI}?game_key=pc%3Ahollow%20knight&family=xbox"),
                    &sam,
                ))
                .await,
        )
        .await;
        assert!(other_family.is_empty());

        let refused = depot
            .send(client_json(Method::PUT, &item, &sam, Some(&layout("Mine"))))
            .await;
        assert_eq!(refused.status(), StatusCode::NOT_FOUND);
        let removed = depot
            .send(client_json(Method::DELETE, &item, &alex, None))
            .await;
        assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    }
}

mod performance {
    use super::*;
    use patina_core::performance::GamePerformance;

    const URI: &str = "/api/v1/social/performance";

    fn report(average: f32, low: f32) -> Value {
        json!({
            "game_key": "switch:celeste",
            "device": "steam_deck",
            "cpu": "AMD Custom APU 0405",
            "gpu": "AMD Custom GPU 0405",
            "emulator_id": "eden",
            "settings_preset": "steam_deck",
            "average_fps": average,
            "low_fps": low,
            "stutter_count": 2,
            "duration_seconds": 1200,
        })
    }

    #[tokio::test]
    async fn reports_are_grouped_by_hardware_and_kept_to_the_latest() {
        let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
        let session = depot.sign_in().await;
        let alex = new_key(&depot, &session, "alex").await.secret;
        let sam = new_key(&depot, &session, "sam").await.secret;

        for (key, average, low) in [(&alex, 40.0, 30.0), (&sam, 44.0, 32.0), (&sam, 50.0, 36.0)] {
            let response = depot
                .send(client_json(
                    Method::POST,
                    URI,
                    key,
                    Some(&report(average, low)),
                ))
                .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
        }
        let mut other = report(90.0, 70.0);
        other["device"] = json!("high_end");
        other["gpu"] = json!("Radeon RX 7800 XT");
        other["settings_preset"] = Value::Null;
        let response = depot
            .send(client_json(Method::POST, URI, &alex, Some(&other)))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        let read = |key: &str| client_request(&format!("{URI}?game_key=switch:celeste"), key);
        let performance: GamePerformance = body(depot.send(read(&sam)).await).await;
        assert_eq!(performance.my_report_count, 2);
        assert_eq!(performance.groups.len(), 2);
        let deck = &performance.groups[0];
        assert_eq!(deck.report_count, 3);
        assert_eq!(deck.average_fps, 44.0, "the median");
        assert_eq!(deck.low_fps, 32.0);
        assert_eq!(performance.groups[1].settings_preset, None);

        let mut broken = report(40.0, 50.0);
        let response = depot
            .send(client_json(Method::POST, URI, &alex, Some(&broken)))
            .await;
        assert_eq!(error_code(response).await, ApiErrorCode::InvalidInput);
        broken = report(40.0, 30.0);
        broken["device"] = json!("toaster");
        let response = depot
            .send(client_json(Method::POST, URI, &alex, Some(&broken)))
            .await;
        assert!(response.status().is_client_error());

        for _ in 0..12 {
            depot
                .send(client_json(
                    Method::POST,
                    URI,
                    &sam,
                    Some(&report(60.0, 45.0)),
                ))
                .await;
        }
        let performance: GamePerformance = body(depot.send(read(&sam)).await).await;
        assert_eq!(performance.my_report_count, 10, "the oldest go first");

        let response = depot
            .send(client_json(
                Method::DELETE,
                &format!("{URI}?game_key=switch:celeste"),
                &sam,
                None,
            ))
            .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let performance: GamePerformance = body(depot.send(read(&sam)).await).await;
        assert_eq!(performance.my_report_count, 0);
        assert_eq!(
            performance
                .groups
                .iter()
                .map(|group| group.report_count)
                .sum::<u32>(),
            2
        );
    }
}

mod scans {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::extract::Query;
    use axum::routing::get;
    use patina_core::emulator_data::SHADER_CACHE_CHECKSUM_HEADER;
    use patina_core::scans::{ScanKind, ScanLookup};

    use super::*;
    use crate::config::{ScreenScraperConfig, Secret};

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfake image data";
    const LOOKUP: &str = "/api/v1/scans?platform=snes&rom_crc32=2d206bf7&size_bytes=4194304\
                          &file_name=Chrono%20Trigger%20(USA).sfc";

    /// ScreenScraper's lookup and media endpoints, counting lookups.
    async fn fake_screenscraper(lookups: Arc<AtomicUsize>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let media_base = format!("{base}/api2");
        let app = Router::new()
            .route(
                "/api2/jeuInfos.php",
                get(move |Query(query): Query<HashMap<String, String>>| {
                    let media_base = media_base.clone();
                    let lookups = lookups.clone();
                    async move {
                        lookups.fetch_add(1, Ordering::SeqCst);
                        assert_eq!(query["crc"], "2D206BF7");
                        assert_eq!(query["sspassword"], "fake-user-password");
                        axum::Json(json!({ "response": { "jeu": {
                            "noms": [{ "region": "us", "text": "Chrono Trigger" }],
                            "medias": [
                                { "type": "box-2D", "region": "us", "format": "png",
                                  "url": format!("{media_base}/mediaJeu.php?devid=leak&jeuid=3&media=front") },
                                { "type": "box-2D-back", "region": "us", "format": "png",
                                  "url": format!("{media_base}/mediaJeu.php?jeuid=3&media=back") },
                                { "type": "box-2D-side", "region": "us", "format": "png",
                                  "url": "http://192.168.1.1/router.png" }
                            ]
                        }}}))
                    }
                }),
            )
            .route(
                "/api2/mediaJeu.php",
                get(|Query(query): Query<HashMap<String, String>>| async move {
                    assert_eq!(query["devpassword"], "fake-dev-password");
                    assert_eq!(query["devid"], "patina-dev", "the stored value was dropped");
                    if query["media"] == "front" {
                        PNG.to_vec()
                    } else {
                        b"NOMEDIA".to_vec()
                    }
                }),
            );
        tokio::spawn(async move { axum::serve(listener, app).await });
        format!("{base}/api2")
    }

    async fn depot(lookups: Arc<AtomicUsize>) -> (Depot, String) {
        let mut depot = Depot::new(AccessMode::Lan).await;
        let mut config = depot.state.config.clone();
        config.screenscraper = Some(ScreenScraperConfig {
            dev_id: "patina-dev".to_owned(),
            dev_password: Secret::new("fake-dev-password"),
            user: "owner".to_owned(),
            password: Secret::new("fake-user-password"),
            api_url: fake_screenscraper(lookups).await,
        });
        depot.state = AppState::new(
            depot.state.pool.clone(),
            config,
            AccessMode::Lan,
            Some(FINGERPRINT.to_owned()),
        );
        let depot = depot.with_owner().await;
        let session = depot.sign_in().await;
        let key = new_key(&depot, &session, "sam").await.secret;
        (depot, key)
    }

    #[tokio::test]
    async fn scans_are_off_until_configured() {
        let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
        let session = depot.sign_in().await;
        let key = new_key(&depot, &session, "sam").await.secret;
        let answer: ScanLookup = body(depot.send(client_request(LOOKUP, &key)).await).await;
        assert_eq!(answer, ScanLookup::NotConfigured);
    }

    #[tokio::test]
    async fn games_are_looked_up_once_and_media_served_from_the_depot() {
        let lookups = Arc::new(AtomicUsize::new(0));
        let (depot, key) = depot(lookups.clone()).await;

        let answer: ScanLookup = body(depot.send(client_request(LOOKUP, &key)).await).await;
        let ScanLookup::Found { title, media } = answer else {
            panic!("the game is found");
        };
        assert_eq!(title, "Chrono Trigger");
        let kinds: Vec<ScanKind> = media.iter().map(|item| item.kind).collect();
        assert_eq!(
            kinds,
            [ScanKind::BoxFront, ScanKind::BoxBack],
            "no outside hosts"
        );
        let stored: Vec<String> = sqlx::query_scalar!("SELECT url FROM screenscraper_media")
            .fetch_all(&depot.state.pool)
            .await
            .unwrap();
        assert!(stored.iter().all(|url| !url.contains("devid")));

        let again: ScanLookup = body(depot.send(client_request(LOOKUP, &key)).await).await;
        assert!(matches!(again, ScanLookup::Found { .. }));
        assert_eq!(
            lookups.load(Ordering::SeqCst),
            1,
            "kept answers cost nothing"
        );

        let uri = format!("/api/v1/scans/media/{}/file", media[0].id);
        let file = depot.send(client_request(&uri, &key)).await;
        assert_eq!(file.status(), StatusCode::OK);
        assert_eq!(file.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(
            file.headers()[SHADER_CACHE_CHECKSUM_HEADER],
            blake3::hash(PNG).to_hex().as_str()
        );
        let bytes = to_bytes(file.into_body(), MAX_TEST_BODY_BYTES)
            .await
            .unwrap();
        assert_eq!(bytes.as_ref(), PNG);

        let missing = format!("/api/v1/scans/media/{}/file", media[1].id);
        let response = depot.send(client_request(&missing, &key)).await;
        assert_eq!(
            response.status(),
            StatusCode::NOT_FOUND,
            "NOMEDIA is not an image"
        );

        let bad = depot
            .send(client_request(
                "/api/v1/scans?platform=pc&rom_crc32=2d206bf7&size_bytes=1&file_name=a",
                &key,
            ))
            .await;
        assert_eq!(bad.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}

mod prices {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::extract::Query;
    use axum::http::HeaderMap;
    use axum::routing::{get, post};
    use patina_core::prices::PriceHistory;

    use super::*;
    use crate::config::{ItadConfig, Secret};

    const GAME_ID: &str = "018d937f-07fc-72ed-8517-d8e24cb1eb22";
    const LOOKUP: &str = "/api/v1/prices?steam_app_id=236850&country=FR";

    fn has_key(headers: &HeaderMap) -> bool {
        headers
            .get("ITAD-API-Key")
            .is_some_and(|value| value == "fake-itad-key")
    }

    /// IsThereAnyDeal's lookup, history and history low, counting lookups.
    async fn fake_itad(lookups: Arc<AtomicUsize>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new()
            .route(
                "/games/lookup/v1",
                get(
                    move |headers: HeaderMap, Query(query): Query<HashMap<String, String>>| {
                        let lookups = lookups.clone();
                        async move {
                            lookups.fetch_add(1, Ordering::SeqCst);
                            assert!(has_key(&headers));
                            assert!(!query.contains_key("key"), "the key stays out of URLs");
                            if query.get("appid").map(String::as_str) != Some("236850") {
                                return axum::Json(json!({ "found": false }));
                            }
                            axum::Json(json!({ "found": true, "game": {
                                "id": GAME_ID, "slug": "europa-universalis-iv",
                                "title": "Europa Universalis IV", "type": "game",
                                "mature": false, "assets": {} } }))
                        }
                    },
                ),
            )
            .route(
                "/games/history/v2",
                get(
                    |headers: HeaderMap, Query(query): Query<HashMap<String, String>>| async move {
                        assert!(has_key(&headers));
                        assert_eq!(query["id"], GAME_ID);
                        assert_eq!(query["country"], "FR");
                        assert!(query.contains_key("since"));
                        axum::Json(json!([
                            { "timestamp": "2022-12-27T11:21:08+01:00",
                              "shop": { "id": 61, "name": "Steam" },
                              "deal": { "price": { "amount": 9.99, "amountInt": 999, "currency": "EUR" },
                                        "regular": { "amount": 39.99, "amountInt": 3999, "currency": "EUR" },
                                        "cut": 75 } }
                        ]))
                    },
                ),
            )
            .route(
                "/games/historylow/v1",
                post(|headers: HeaderMap, axum::Json(ids): axum::Json<Vec<String>>| async move {
                    assert!(has_key(&headers));
                    assert_eq!(ids, [GAME_ID]);
                    axum::Json(json!([{ "id": GAME_ID, "low": {
                        "shop": { "id": 61, "name": "Steam" },
                        "price": { "amount": 4.99, "amountInt": 499, "currency": "EUR" },
                        "regular": { "amount": 39.99, "amountInt": 3999, "currency": "EUR" },
                        "cut": 88, "timestamp": "2021-06-24T19:00:00+02:00" } }]))
                }),
            );
        tokio::spawn(async move { axum::serve(listener, app).await });
        base
    }

    async fn depot(lookups: Arc<AtomicUsize>) -> (Depot, String) {
        let mut depot = Depot::new(AccessMode::Lan).await;
        let mut config = depot.state.config.clone();
        config.itad = Some(ItadConfig {
            api_key: Secret::new("fake-itad-key"),
            api_url: fake_itad(lookups).await,
        });
        depot.state = AppState::new(
            depot.state.pool.clone(),
            config,
            AccessMode::Lan,
            Some(FINGERPRINT.to_owned()),
        );
        let depot = depot.with_owner().await;
        let session = depot.sign_in().await;
        let key = new_key(&depot, &session, "sam").await.secret;
        (depot, key)
    }

    #[tokio::test]
    async fn prices_are_off_until_configured_and_need_a_key() {
        let depot = Depot::new(AccessMode::Lan).await.with_owner().await;
        let session = depot.sign_in().await;
        let key = new_key(&depot, &session, "sam").await.secret;
        let answer: PriceHistory = body(depot.send(client_request(LOOKUP, &key)).await).await;
        assert_eq!(answer, PriceHistory::NotConfigured);
        let anonymous = depot
            .send(Request::get(LOOKUP).body(Body::empty()).unwrap())
            .await;
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn prices_are_fetched_once_and_never_show_the_key() {
        let lookups = Arc::new(AtomicUsize::new(0));
        let (depot, key) = depot(lookups.clone()).await;

        let response = depot.send(client_request(LOOKUP, &key)).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), MAX_TEST_BODY_BYTES)
            .await
            .unwrap();
        assert!(
            !String::from_utf8_lossy(&bytes).contains("fake-itad-key"),
            "the key is never sent to launchers"
        );
        let PriceHistory::Found {
            title,
            page_url,
            history,
            lowest,
            ..
        } = serde_json::from_slice(&bytes).unwrap()
        else {
            panic!("the game is found");
        };
        assert_eq!(title, "Europa Universalis IV");
        assert_eq!(
            page_url,
            "https://isthereanydeal.com/game/europa-universalis-iv/"
        );
        assert_eq!(history[0].price_cents, 999);
        assert_eq!(lowest.unwrap().price_cents, 499);

        let again: PriceHistory = body(depot.send(client_request(LOOKUP, &key)).await).await;
        assert!(matches!(again, PriceHistory::Found { .. }));
        assert_eq!(
            lookups.load(Ordering::SeqCst),
            1,
            "kept answers cost nothing"
        );

        let unknown: PriceHistory = body(
            depot
                .send(client_request(
                    "/api/v1/prices?steam_app_id=1&country=FR",
                    &key,
                ))
                .await,
        )
        .await;
        assert_eq!(unknown, PriceHistory::NotFound);

        let bad = depot
            .send(client_request("/api/v1/prices?country=fr&title=x", &key))
            .await;
        assert_eq!(bad.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}

mod root {
    use super::*;

    fn get(uri: &str) -> Request<Body> {
        Request::get(uri).body(Body::empty()).unwrap()
    }

    /// A Depot with a one-page admin UI, beside a file it must never serve.
    async fn depot(mode: AccessMode) -> (Depot, tempfile::TempDir) {
        let files = tempfile::tempdir().unwrap();
        let admin = files.path().join("admin");
        std::fs::create_dir_all(&admin).unwrap();
        std::fs::write(admin.join("index.html"), "admin page").unwrap();
        std::fs::write(files.path().join("outside.txt"), "outside").unwrap();
        let mut depot = Depot::new(mode).await;
        let mut config = depot.state.config.clone();
        config.admin_dir = Some(admin);
        depot.state = AppState::new(
            depot.state.pool.clone(),
            config,
            mode,
            Some(FINGERPRINT.to_owned()),
        );
        (depot, files)
    }

    #[tokio::test]
    async fn goes_to_the_admin_ui() {
        let (depot, _files) = depot(AccessMode::Lan).await;
        let response = depot.send(get("/")).await;
        assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(response.headers()[header::LOCATION], "/admin/");
        assert_eq!(
            depot.send(get("/fr/")).await.status(),
            StatusCode::NOT_FOUND
        );
        let api = depot.send(get("/api/v1/games")).await;
        assert_eq!(api.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn never_leaves_the_admin_folder() {
        let (depot, _files) = depot(AccessMode::Lan).await;
        for uri in [
            "/admin/../outside.txt",
            "/admin/%2e%2e/outside.txt",
            "/admin/..%2foutside.txt",
        ] {
            let response = depot.send(get(uri)).await;
            let bytes = axum::body::to_bytes(response.into_body(), 1024)
                .await
                .unwrap();
            assert_ne!(bytes, "outside".as_bytes(), "{uri}");
        }
    }

    #[tokio::test]
    async fn follows_the_access_mode() {
        let (depot, _files) = depot(AccessMode::Lan).await;
        let response = depot.from("203.0.113.9:4000").send(get("/")).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
}

mod sources {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::extract::Query;
    use axum::http::HeaderMap;
    use axum::routing::{get, post};
    use patina_core::sources::{DepotSources, SourceAnswer};

    use super::*;
    use crate::config::{IgdbKeys, Secret, SourcesConfig};

    const LOOKUP: &str = "/api/v1/sources/lookup";
    const STEAM_ID: &str = "76561197960287930";
    const KEYS: [&str; 3] = ["fake-igdb-secret", "fake-token", "fake-steam-key"];

    fn lookup(key: &str, request: &Value) -> Request<Body> {
        let mut built = json_request(Method::POST, LOOKUP, request);
        built.headers_mut().insert(
            header::AUTHORIZATION,
            format!("Bearer {key}").parse().unwrap(),
        );
        built
    }

    /// IGDB with its token, and Steam: one player is private, one breaks.
    async fn fake_services(asked: Arc<AtomicUsize>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new()
            .route(
                "/token",
                post(|body: String| async move {
                    assert!(body.contains("client_secret=fake-igdb-secret"));
                    axum::Json(json!({ "access_token": "fake-token", "expires_in": 5_000_000 }))
                }),
            )
            .route(
                "/games",
                post(move |headers: HeaderMap, body: String| async move {
                    asked.fetch_add(1, Ordering::SeqCst);
                    assert_eq!(headers["Client-ID"], "fake-id");
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fake-token");
                    assert!(body.starts_with("search \"Halo\";"));
                    axum::Json(json!([{ "name": "Halo" }]))
                }),
            )
            .route(
                "/ISteamUserStats/GetPlayerAchievements/v1/",
                get(|Query(query): Query<HashMap<String, String>>| async move {
                    assert_eq!(query["key"], "fake-steam-key");
                    assert_eq!(query["steamid"], STEAM_ID);
                    match query["appid"].as_str() {
                        "1" => StatusCode::FORBIDDEN,
                        _ => StatusCode::INTERNAL_SERVER_ERROR,
                    }
                }),
            );
        tokio::spawn(async move { axum::serve(listener, app).await });
        base
    }

    async fn depot(asked: Arc<AtomicUsize>) -> (Depot, String) {
        let mut depot = Depot::new(AccessMode::Lan).await;
        let mut config = depot.state.config.clone();
        config.sources = SourcesConfig {
            igdb: Some(IgdbKeys {
                client_id: "fake-id".to_owned(),
                client_secret: Secret::new("fake-igdb-secret"),
            }),
            steam: Some(Secret::new("fake-steam-key")),
            test_url: Some(fake_services(asked).await),
            ..SourcesConfig::default()
        };
        depot.state = AppState::new(
            depot.state.pool.clone(),
            config,
            AccessMode::Lan,
            Some(FINGERPRINT.to_owned()),
        );
        let depot = depot.with_owner().await;
        let session = depot.sign_in().await;
        let key = new_key(&depot, &session, "sam").await.secret;
        (depot, key)
    }

    #[tokio::test]
    async fn a_lookup_costs_one_request_and_never_shows_a_key() {
        let asked = Arc::new(AtomicUsize::new(0));
        let (depot, key) = depot(asked.clone()).await;
        let request = json!({ "kind": "igdb_game", "title": "Halo", "platform": "xbox360" });
        for _ in 0..2 {
            let response = depot.send(lookup(&key, &request)).await;
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = to_bytes(response.into_body(), MAX_TEST_BODY_BYTES)
                .await
                .unwrap();
            let text = String::from_utf8_lossy(&bytes);
            assert!(KEYS.iter().all(|key| !text.contains(key)));
            assert_eq!(
                serde_json::from_slice::<SourceAnswer>(&bytes).unwrap(),
                SourceAnswer::Found {
                    body: r#"[{"name":"Halo"}]"#.to_owned()
                }
            );
        }
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn launchers_learn_which_services_work() {
        let (depot, key) = depot(Arc::default()).await;
        let found: DepotSources =
            body(depot.send(client_request("/api/v1/sources", &key)).await).await;
        assert_eq!(
            found,
            DepotSources {
                igdb: true,
                steam: true,
                ..DepotSources::default()
            }
        );
        let unlocks = |app_id: u32| json!({ "kind": "steam_unlocks", "steam_id": STEAM_ID, "app_id": app_id });
        for (request, expected) in [
            (unlocks(1), SourceAnswer::Private),
            (unlocks(2), SourceAnswer::Unavailable),
            (
                json!({ "kind": "modio_games", "query": "Halo" }),
                SourceAnswer::NotConfigured,
            ),
        ] {
            let answer: SourceAnswer = body(depot.send(lookup(&key, &request)).await).await;
            assert_eq!(answer, expected);
        }
    }

    #[tokio::test]
    async fn lookups_need_a_key_and_stay_on_the_list() {
        let (depot, key) = depot(Arc::default()).await;
        let request = json!({ "kind": "igdb_game", "title": "Halo", "platform": "xbox360" });
        for anonymous in [
            json_request(Method::POST, LOOKUP, &request),
            Request::get("/api/v1/sources").body(Body::empty()).unwrap(),
        ] {
            let status = depot.send(anonymous).await.status();
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }
        for request in [
            json!({ "kind": "url", "url": "http://127.0.0.1/" }),
            json!({ "kind": "steam_owned", "steam_id": "1&key=x" }),
            json!({ "kind": "igdb_series", "name": "" }),
        ] {
            let status = depot.send(lookup(&key, &request)).await.status();
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        }
    }
}
