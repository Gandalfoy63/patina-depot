//! End-to-end checks of settings, diagnostics, setup and restart. No test
//! leaves this machine: services are played by a local server.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::Query;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use axum::routing::{get, post};
use patina_core::api::{AccessMode, AdminSession, ApiErrorCode, DepotSettings};
use patina_core::depot_settings::{
    CheckState, ChecklistStep, DepotRun, DiagnosticsReport, DiagnosticsText, LogLine, OwnerStatus,
    ProxiesView, ServiceTestResult, SettingField, SettingProblemReason, SettingSource,
    SettingsErrorBody, SettingsView, SetupChecklist, TestOutcome,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::layer::SubscriberExt;

use crate::api_tests::{
    Depot, OWNER_PASSWORD, admin_request, body, error_code, json_request, new_key,
};
use crate::auth::{self, password};
use crate::logs::{Buffer, Logs};
use crate::runtime::{Run, StartProblem};
use crate::settings::store::{self, Stage};
use crate::settings::vault::{KEY_FILE, Vault};
use crate::settings::{Environment, catalogue, test_environment};
use crate::state::AppState;
use crate::{config, db, server};

const VALUES: &str = "/api/v1/admin/settings/values";

type Session = (String, String);

/// A signed-in Depot with this environment; services answer at `test_url`.
async fn depot(environment: &[(&str, &str)], test_url: Option<String>) -> (Depot, Session) {
    let mut depot = Depot::new(AccessMode::Lan).await.with_owner().await;
    let mut config = depot.state.config.clone();
    config.public_url = Some("https://localhost:8787".to_owned());
    config.sources.test_url = test_url;
    let run = Run::with_environment(
        &config.data_dir,
        AccessMode::Lan,
        test_environment(environment),
    );
    depot.state = AppState::for_run(
        depot.state.pool.clone(),
        config,
        AccessMode::Lan,
        Some("ab12".to_owned()),
        run,
    );
    let session = depot.sign_in().await;
    (depot, session)
}

fn changes(pairs: &[(&str, &str)]) -> Value {
    let changes: Vec<Value> = pairs
        .iter()
        .map(|(name, value)| json!({ "name": name, "value": value }))
        .collect();
    json!({ "changes": changes })
}

async fn call(
    depot: &Depot,
    session: &Session,
    method: Method,
    uri: &str,
    value: Option<&Value>,
) -> (StatusCode, String) {
    let response = depot.send(admin_request(method, uri, session, value)).await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

async fn save(depot: &Depot, session: &Session, pairs: &[(&str, &str)]) -> SettingsView {
    let (status, text) = call(depot, session, Method::PUT, VALUES, Some(&changes(pairs))).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    serde_json::from_str(&text).unwrap()
}

fn field<'view>(view: &'view SettingsView, name: &str) -> &'view SettingField {
    view.settings
        .iter()
        .find(|setting| setting.name == name)
        .unwrap()
}

#[tokio::test]
async fn every_endpoint_needs_the_owner_and_the_csrf_token() {
    let (depot, session) = depot(&[], None).await;
    let endpoints = [
        (Method::GET, VALUES),
        (Method::PUT, VALUES),
        (Method::DELETE, "/api/v1/admin/settings/values/public_url"),
        (Method::GET, "/api/v1/admin/settings/proxies"),
        (Method::POST, "/api/v1/admin/settings/services/steam/test"),
        (Method::GET, "/api/v1/admin/run"),
        (Method::POST, "/api/v1/admin/restart"),
        (Method::GET, "/api/v1/admin/diagnostics"),
        (Method::POST, "/api/v1/admin/diagnostics"),
        (Method::GET, "/api/v1/admin/diagnostics/report"),
        (Method::GET, "/api/v1/admin/diagnostics/log"),
        (Method::GET, "/api/v1/admin/setup"),
        (Method::PUT, "/api/v1/admin/setup"),
    ];
    for (method, uri) in endpoints {
        let anonymous = depot
            .send(json_request(method.clone(), uri, &json!({})))
            .await;
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(error_code(anonymous).await, ApiErrorCode::Unauthorized);
        if method == Method::GET {
            continue;
        }
        let without_token = (session.0.clone(), "wrong".to_owned());
        let refused = depot
            .send(admin_request(
                method.clone(),
                uri,
                &without_token,
                Some(&json!({})),
            ))
            .await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN, "{method} {uri}");
    }
    assert!(!depot.state.run.is_restarting());
}

#[tokio::test]
async fn anyone_learns_only_whether_there_is_an_owner() {
    let depot = Depot::new(AccessMode::Lan).await;
    let ask = || {
        Request::get("/api/v1/admin/owner")
            .body(Body::empty())
            .unwrap()
    };
    let before: Value = body(depot.send(ask()).await).await;
    assert_eq!(before, json!({ "has_owner": false }));
    let depot = depot.with_owner().await;
    let after: OwnerStatus = body(depot.send(ask()).await).await;
    assert!(after.has_owner);
}

#[tokio::test]
async fn saved_values_win_and_clearing_goes_back() {
    let (depot, session) = depot(
        &[
            (config::PUBLIC_URL, "https://environment.example.org"),
            (config::STEAM_API_KEY, "fake-environment-key"),
            (config::STORAGE_PATHS, "/games:/more"),
        ],
        None,
    )
    .await;
    let (_, text) = call(&depot, &session, Method::GET, VALUES, None).await;
    assert!(!text.contains("fake-environment-key"));
    let view: SettingsView = serde_json::from_str(&text).unwrap();
    assert!(!view.needs_restart);
    let public_url = field(&view, "public_url");
    assert_eq!(public_url.source, SettingSource::Environment);
    assert_eq!(
        field(&view, "storage_paths").value.as_deref(),
        Some("/games\n/more")
    );
    let steam = field(&view, "steam_api_key");
    assert!(steam.is_set && steam.value.is_none());
    assert_eq!(field(&view, "backup_dir").source, SettingSource::None);

    let view = save(
        &depot,
        &session,
        &[("public_url", "https://page.example.org")],
    )
    .await;
    let public_url = field(&view, "public_url");
    assert_eq!(
        public_url.value.as_deref(),
        Some("https://page.example.org")
    );
    assert_eq!(public_url.source, SettingSource::Settings);
    assert!(public_url.needs_restart && public_url.has_environment_value && view.needs_restart);
    assert_eq!(
        view.discord_redirect_url.as_deref(),
        Some("https://page.example.org/api/v1/auth/discord/callback")
    );

    let (status, text) = call(
        &depot,
        &session,
        Method::DELETE,
        "/api/v1/admin/settings/values/public_url",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let view: SettingsView = serde_json::from_str(&text).unwrap();
    assert_eq!(
        field(&view, "public_url").value.as_deref(),
        Some("https://environment.example.org")
    );
    assert!(!view.needs_restart);
    let (status, _) = call(
        &depot,
        &session,
        Method::DELETE,
        "/api/v1/admin/settings/values/data_dir",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_refused_change_saves_nothing_and_says_what_is_expected() {
    let (depot, session) = depot(&[], None).await;
    let request = changes(&[
        ("log_level", "debug"),
        ("backup_keep", "9999"),
        ("igdb_client_id", "fake-id"),
    ]);
    let french = {
        let mut request = admin_request(Method::PUT, VALUES, &session, Some(&request));
        request
            .headers_mut()
            .insert(header::ACCEPT_LANGUAGE, "fr-FR".parse().unwrap());
        request
    };
    let response = depot.send(french).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let error: SettingsErrorBody = body(response).await;
    assert_eq!(error.code, ApiErrorCode::InvalidInput);
    let problem = |name: &str| {
        error
            .problems
            .iter()
            .find(|problem| problem.name == name)
            .unwrap()
    };
    assert_eq!(problem("backup_keep").reason, SettingProblemReason::Invalid);
    assert_eq!(
        problem("backup_keep").message,
        "Utilisez un nombre entier de 1 à 365."
    );
    assert_eq!(
        problem("igdb_client_secret").reason,
        SettingProblemReason::Missing
    );
    let saved = store::load(&depot.state.pool, &depot.state.run.vault, Stage::Saved)
        .await
        .unwrap();
    assert_eq!(saved.values, crate::settings::Values::default());
}

/// Plays every service. The right key is `good-...`; with another, each
/// answers as the real one was seen to on 2026-12-22.
async fn fake_services() -> String {
    async fn igdb_token(body: String) -> (StatusCode, String) {
        if body.contains("client_secret=good") {
            let token = json!({ "access_token": "fake", "expires_in": 9000 });
            (StatusCode::OK, token.to_string())
        } else {
            (
                StatusCode::BAD_REQUEST,
                r#"{"message":"invalid client"}"#.to_owned(),
            )
        }
    }
    async fn by_header(headers: HeaderMap) -> (StatusCode, String) {
        let is_good = headers
            .values()
            .filter_map(|value| value.to_str().ok())
            .any(|value| value.contains("good"));
        if is_good {
            let answer = json!({
                "id": "1", "found": false, "appName": "Prowlarr", "version": "2.1.0",
            });
            (StatusCode::OK, answer.to_string())
        } else {
            (
                StatusCode::UNAUTHORIZED,
                "the key bad-key is wrong".to_owned(),
            )
        }
    }
    async fn feed(Query(query): Query<Vec<(String, String)>>) -> String {
        if query.iter().any(|(_, value)| value.starts_with("good")) {
            "<?xml version=\"1.0\"?><rss><channel></channel></rss>".to_owned()
        } else {
            "<?xml version=\"1.0\"?><error code=\"100\" description=\"bad\"/>".to_owned()
        }
    }
    async fn screenscraper(Query(query): Query<Vec<(String, String)>>) -> (StatusCode, String) {
        if query
            .iter()
            .any(|(name, value)| name == "sspassword" && value.starts_with("good"))
        {
            let answer = json!({ "response": { "ssuser": { "id": "sam" } } });
            (StatusCode::OK, answer.to_string())
        } else {
            (StatusCode::FORBIDDEN, "Erreur de login".to_owned())
        }
    }
    let app = Router::new()
        .route("/token", post(igdb_token))
        .route("/ssuserInfos.php", get(screenscraper))
        .route("/feed", get(feed))
        .route("/page", get(|| async { "<html>a router's page</html>" }))
        .route(
            "/v1",
            post(|| async { json!({ "status": "ok", "version": "3.4.0" }).to_string() }),
        )
        .route(
            "/broken/v1",
            post(|| async { (StatusCode::BAD_GATEWAY, "down") }),
        )
        .route(
            "/api/v2/app/version",
            get(|headers: HeaderMap| async move {
                let is_good = headers
                    .get(header::AUTHORIZATION)
                    .is_some_and(|value| value.to_str().unwrap_or_default().contains("good"));
                if is_good {
                    (StatusCode::OK, "v5.2.0")
                } else {
                    (StatusCode::FORBIDDEN, "Forbidden")
                }
            }),
        )
        .fallback(by_header);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

async fn test_service(
    depot: &Depot,
    session: &Session,
    service: &str,
    values: &[(&str, &str)],
) -> ServiceTestResult {
    let values = changes(values)["changes"].take();
    let (status, text) = call(
        depot,
        session,
        Method::POST,
        &format!("/api/v1/admin/settings/services/{service}/test"),
        Some(&json!({ "values": values })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{service}: {text}");
    assert!(
        !text.contains("bad-key") && !text.contains("good-key"),
        "{text}"
    );
    serde_json::from_str(&text).unwrap()
}

/// A service, the values typed for it, and what the test should say.
type Case<'case> = (&'case str, Vec<(&'case str, &'case str)>, TestOutcome);

#[tokio::test]
async fn each_service_says_whether_it_works() {
    let url = fake_services().await;
    let (depot, session) = depot(&[], Some(url.clone())).await;
    let feed = |key: &str| format!("{url}/feed?apikey={key}");
    let (good_feed, bad_feed) = (feed("good-key"), feed("bad-key"));
    let cases: Vec<Case<'_>> = vec![
        (
            "igdb",
            vec![("igdb_client_id", "id"), ("igdb_client_secret", "bad-key")],
            TestOutcome::Refused,
        ),
        (
            "steamgriddb",
            vec![("steamgriddb_api_key", "good-key")],
            TestOutcome::Works,
        ),
        (
            "steamgriddb",
            vec![("steamgriddb_api_key", "bad-key")],
            TestOutcome::Refused,
        ),
        (
            "itad",
            vec![("itad_api_key", "good-key")],
            TestOutcome::Works,
        ),
        (
            "itad",
            vec![("itad_api_key", "bad-key")],
            TestOutcome::Refused,
        ),
        (
            "screenscraper",
            vec![
                ("screenscraper_dev_id", "dev"),
                ("screenscraper_dev_password", "pw"),
                ("screenscraper_user", "sam"),
                ("screenscraper_password", "good-key"),
            ],
            TestOutcome::Works,
        ),
        (
            "prowlarr",
            vec![("prowlarr_url", &url), ("prowlarr_api_key", "bad-key")],
            TestOutcome::Refused,
        ),
        (
            "torznab",
            vec![("torznab_urls", &good_feed)],
            TestOutcome::Works,
        ),
        (
            "torznab",
            vec![("torznab_urls", &bad_feed)],
            TestOutcome::Refused,
        ),
        (
            "flaresolverr",
            vec![("flaresolverr_url", &url)],
            TestOutcome::Works,
        ),
        (
            "qbittorrent",
            vec![
                ("qbittorrent_url", &url),
                ("qbittorrent_api_key", "good-key"),
            ],
            TestOutcome::Works,
        ),
        (
            "qbittorrent",
            vec![
                ("qbittorrent_url", &url),
                ("qbittorrent_api_key", "bad-key"),
            ],
            TestOutcome::Refused,
        ),
        (
            "discord",
            vec![("discord_bot_token", "good-key")],
            TestOutcome::Works,
        ),
        (
            "discord",
            vec![("discord_bot_token", "bad-key")],
            TestOutcome::Refused,
        ),
        ("steam", vec![], TestOutcome::NotConfigured),
    ];
    for (service, values, expected) in cases {
        let result = test_service(&depot, &session, service, &values).await;
        assert_eq!(result.outcome, expected, "{service}");
        assert!(result.message.ends_with('.'), "{}", result.message);
    }
    let broken = format!("{url}/broken");
    let page = format!("{url}/page?x=");
    let result = test_service(
        &depot,
        &session,
        "flaresolverr",
        &[("flaresolverr_url", &broken)],
    )
    .await;
    assert_eq!(result.outcome, TestOutcome::Unreachable);
    let result = test_service(&depot, &session, "torznab", &[("torznab_urls", &page)]).await;
    assert_eq!(result.outcome, TestOutcome::Unexpected);
    let result = test_service(
        &depot,
        &session,
        "prowlarr",
        &[("prowlarr_url", &url), ("prowlarr_api_key", "good-key")],
    )
    .await;
    assert_eq!(result.version.as_deref(), Some("2.1.0"));

    // Typed values were for the test only.
    let saved = store::load(&depot.state.pool, &depot.state.run.vault, Stage::Saved)
        .await
        .unwrap();
    assert_eq!(saved.values, crate::settings::Values::default());

    // Two more reach the limit of 20 a minute.
    for _ in 0..2 {
        test_service(&depot, &session, "steam", &[]).await;
    }
    let (status, _) = call(
        &depot,
        &session,
        Method::POST,
        "/api/v1/admin/settings/services/steam/test",
        Some(&json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, _) = call(
        &depot,
        &session,
        Method::POST,
        "/api/v1/admin/settings/services/sony/test",
        Some(&json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Remembers every request it gets, whole, and answers them all with `answer`.
async fn recorder(answer: (StatusCode, HeaderMap)) -> (String, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new().fallback({
        let seen = seen.clone();
        move |request: Request<Body>| async move {
            let (parts, body) = request.into_parts();
            let body = to_bytes(body, 64 * 1024).await.unwrap();
            let text = format!("{parts:?} {}", String::from_utf8_lossy(&body));
            seen.lock().unwrap().push(text);
            answer
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    (format!("http://{address}"), seen)
}

#[tokio::test]
async fn a_test_never_sends_a_saved_secret_to_another_server() {
    let (other, seen) = recorder((StatusCode::FORBIDDEN, HeaderMap::new())).await;
    let (depot, session) = depot(
        &[
            (config::IMPORT_DIR, "/import"),
            (config::PROWLARR_URL, "http://127.0.0.1:9"),
            (config::PROWLARR_API_KEY, "mark-environment"),
        ],
        None,
    )
    .await;
    save(
        &depot,
        &session,
        &[
            ("qbittorrent_url", "http://127.0.0.1:9"),
            ("qbittorrent_username", "sam"),
            ("qbittorrent_password", "mark-saved"),
            ("torznab_urls", "http://127.0.0.1:9/api?apikey=mark-feed"),
        ],
    )
    .await;
    let test = async |service: &str, values: &[(&str, &str)]| {
        let values = changes(values)["changes"].take();
        let uri = format!("/api/v1/admin/settings/services/{service}/test");
        let body = json!({ "values": values });
        call(&depot, &session, Method::POST, &uri, Some(&body)).await
    };
    for (service, address, secret) in [
        ("qbittorrent", "qbittorrent_url", "qbittorrent_password"),
        ("prowlarr", "prowlarr_url", "prowlarr_api_key"),
    ] {
        let (status, text) = test(service, &[(address, &other)]).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{text}");
        let error: SettingsErrorBody = serde_json::from_str(&text).unwrap();
        assert_eq!(error.problems.len(), 1);
        assert_eq!(error.problems[0].name, secret);
        assert_eq!(error.problems[0].reason, SettingProblemReason::TypeAgain);
    }
    // A setting of another service is not for this test.
    let (status, _) = test("torznab", &[("flaresolverr_url", &other)]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // Nor does saving the address let the next start do it.
    for name in ["qbittorrent_url", "prowlarr_url", "flaresolverr_url"] {
        let change = changes(&[(name, &other)]);
        let (status, _) = call(&depot, &session, Method::PUT, VALUES, Some(&change)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}");
    }
    assert!(seen.lock().unwrap().is_empty(), "nothing was sent");

    // With the secret typed again, only the typed one goes there.
    let typed = [
        ("prowlarr_url", other.as_str()),
        ("prowlarr_api_key", "typed-again"),
    ];
    let (status, _) = test("prowlarr", &typed).await;
    assert_eq!(status, StatusCode::OK);
    let seen = seen.lock().unwrap().join("\n");
    assert!(seen.contains("typed-again") && !seen.contains("mark-"));
}

#[tokio::test]
async fn a_key_does_not_follow_a_redirect_to_another_server() {
    let (other, seen) = recorder((StatusCode::OK, HeaderMap::new())).await;
    let mut location = HeaderMap::new();
    location.insert(header::LOCATION, format!("{other}/login").parse().unwrap());
    let (first, asked) = recorder((StatusCode::FOUND, location)).await;
    let (depot, session) = depot(&[], Some(first.clone())).await;
    let feed = format!("{first}/api?apikey=mark-feed");
    let cases: Vec<Case<'_>> = vec![
        (
            "prowlarr",
            vec![("prowlarr_url", &first), ("prowlarr_api_key", "mark-key")],
            TestOutcome::Unexpected,
        ),
        (
            "torznab",
            vec![("torznab_urls", &feed)],
            TestOutcome::Unexpected,
        ),
        (
            "flaresolverr",
            vec![("flaresolverr_url", &first)],
            TestOutcome::Unexpected,
        ),
        (
            "screenscraper",
            vec![
                ("screenscraper_dev_id", "dev"),
                ("screenscraper_dev_password", "mark-dev"),
                ("screenscraper_user", "sam"),
                ("screenscraper_password", "mark-user"),
            ],
            TestOutcome::Unexpected,
        ),
    ];
    let count = cases.len();
    for (service, values, expected) in cases {
        let result = test_service(&depot, &session, service, &values).await;
        assert_eq!(result.outcome, expected, "{service}");
    }
    assert_eq!(asked.lock().unwrap().len(), count);
    assert!(
        seen.lock().unwrap().is_empty(),
        "the other server is left alone"
    );
}

#[tokio::test]
async fn no_answer_ever_holds_a_secret() {
    const MARK: &str = "sealed-mark";
    let url = fake_services().await;
    let (depot, session) = depot(&[], Some(url.clone())).await;
    let logs = depot.state.run.logs.clone();
    let subscriber = tracing_subscriber::registry().with(Buffer(logs.clone()));
    // Every log line of this thread goes to the buffer the page reads.
    let _logging = tracing::subscriber::set_default(subscriber);

    let mut answers = Vec::new();
    let mut ask = async |method: Method, uri: &str, value: Option<Value>| {
        let (status, text) = call(&depot, &session, method, uri, value.as_ref()).await;
        answers.push((format!("{uri} {status}"), text));
        status
    };
    let secrets: Vec<(String, String)> = catalogue::CATALOGUE
        .iter()
        .filter(|definition| definition.is_secret())
        // One of qBittorrent's two sign-ins.
        .filter(|definition| definition.name != catalogue::QBITTORRENT_API_KEY)
        .map(|definition| {
            let value = if definition.is_list() {
                format!("{url}/feed?apikey={MARK}")
            } else {
                format!("{MARK}-{}", definition.name)
            };
            (definition.name.to_owned(), value)
        })
        .collect();
    let import = tempfile::tempdir().unwrap();
    let mut all: Vec<(&str, &str)> = secrets
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    all.extend([
        ("igdb_client_id", "id"),
        ("screenscraper_dev_id", "dev"),
        ("screenscraper_user", "sam"),
        ("discord_client_id", "123456789"),
        ("public_url", "https://depot.example.org"),
        ("prowlarr_url", url.as_str()),
        ("qbittorrent_url", url.as_str()),
        ("qbittorrent_username", "sam"),
        ("import_dir", import.path().to_str().unwrap()),
    ]);
    assert_eq!(
        ask(Method::PUT, VALUES, Some(changes(&all))).await,
        StatusCode::OK
    );
    ask(Method::GET, VALUES, None).await;
    for service in [
        "igdb",
        "steam",
        "torznab",
        "qbittorrent",
        "prowlarr",
        "discord",
    ] {
        let uri = format!("/api/v1/admin/settings/services/{service}/test");
        ask(Method::POST, &uri, Some(json!({}))).await;
    }
    // Refusals: a wrong shape, a wrong name, a wrong value.
    let mark = format!("{MARK} with a space\u{7}");
    for value in [
        json!({ "changes": MARK }),
        json!({ "changes": [{ "name": MARK, "value": MARK }] }),
        changes(&[("steam_api_key", mark.as_str())]),
        changes(&[("torznab_urls", &format!("ftp://{MARK}"))]),
        changes(&[("public_url", &format!("https://sam:{MARK}@host"))]),
    ] {
        assert_eq!(
            ask(Method::PUT, VALUES, Some(value)).await,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    tracing::warn!(
        url = format!("{url}/feed?apikey={MARK}"),
        "a line with {MARK}-steam_api_key"
    );
    ask(Method::POST, "/api/v1/admin/diagnostics", None).await;
    ask(Method::GET, "/api/v1/admin/diagnostics", None).await;
    ask(Method::GET, "/api/v1/admin/diagnostics/report", None).await;
    ask(Method::GET, "/api/v1/admin/diagnostics/log", None).await;
    ask(Method::GET, "/api/v1/admin/run", None).await;
    ask(Method::GET, "/api/v1/admin/setup", None).await;
    ask(Method::GET, "/api/v1/admin/settings", None).await;
    ask(Method::GET, "/api/v1/admin/dashboard", None).await;
    for (request, text) in &answers {
        assert!(!text.contains(MARK), "{request}: {text}");
    }
    assert!(!format!("{:?}", logs.recent(None, None)).contains(MARK));
    let log = &answers
        .iter()
        .find(|(request, _)| request.contains("/log"))
        .unwrap()
        .1;
    let lines: Vec<LogLine> = serde_json::from_str(log).unwrap();
    assert!(
        lines
            .iter()
            .any(|line| line.message.starts_with("a line with [hidden]"))
    );
}

#[tokio::test]
async fn diagnostics_explain_and_the_report_names_nobody() {
    let url = fake_services().await;
    let (mut depot, _) = depot(&[], Some(url)).await;
    let storage = tempfile::tempdir().unwrap();
    let mut config = depot.state.config.clone();
    config.storage_paths = vec![storage.path().to_owned(), "/absent/games".into()];
    // The key was lost: what it sealed no longer opens.
    let elsewhere = tempfile::tempdir().unwrap();
    let lost = Vault::open(elsewhere.path(), None);
    let steam = catalogue::find("steam_api_key").unwrap();
    store::save(
        &depot.state.pool,
        &lost,
        &[(steam, Some("fake-steam-key".to_owned()))],
    )
    .await
    .unwrap();
    depot.state = AppState::new(
        depot.state.pool.clone(),
        config,
        AccessMode::Lan,
        Some("ab12".to_owned()),
    );
    let session = depot.sign_in().await;
    new_key(&depot, &session, "robin").await;

    let (status, text) = call(
        &depot,
        &session,
        Method::POST,
        "/api/v1/admin/diagnostics",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let report: DiagnosticsReport = serde_json::from_str(&text).unwrap();
    assert_eq!(report.state, CheckState::Problem);
    assert_eq!(report.checks[0].state, CheckState::Problem, "worst first");
    let state_of = |code: &str| {
        report
            .checks
            .iter()
            .find(|check| check.code == code)
            .map(|check| check.state)
    };
    assert_eq!(state_of("start_ok"), Some(CheckState::Ok));
    assert_eq!(state_of("database_ok"), Some(CheckState::Ok));
    assert_eq!(state_of("data_folder_ok"), Some(CheckState::Ok));
    assert_eq!(state_of("storage_empty"), Some(CheckState::Warning));
    assert_eq!(state_of("storage_missing"), Some(CheckState::Problem));
    assert_eq!(state_of("backup_off"), Some(CheckState::Warning));
    assert_eq!(
        state_of("public_address_loopback"),
        Some(CheckState::Warning)
    );
    assert_eq!(state_of("secrets_unreadable"), Some(CheckState::Problem));
    for check in &report.checks {
        assert!(
            check.state == CheckState::Ok || check.fix.is_some(),
            "{}",
            check.id
        );
    }

    depot.state.run.logs.hide(["fake-steam-key".to_owned()]);
    let subscriber = tracing_subscriber::registry().with(Buffer(depot.state.run.logs.clone()));
    tracing::subscriber::with_default(subscriber, || {
        tracing::warn!(
            user = "robin",
            address = "192.168.1.77",
            "fake-steam-key in /home/robin/x"
        );
    });
    let (_, text) = call(
        &depot,
        &session,
        Method::GET,
        "/api/v1/admin/diagnostics/report",
        None,
    )
    .await;
    let report: DiagnosticsText = serde_json::from_str(&text).unwrap();
    assert!(report.text.contains("storage_missing"));
    for private in ["robin", "192.168.1.77", "fake-steam-key", "localhost"] {
        assert!(!report.text.contains(private), "{private}: {}", report.text);
    }

    // The unreadable secret is shown as not set, and other settings save.
    let view = save(&depot, &session, &[("log_level", "debug")]).await;
    let steam = field(&view, "steam_api_key");
    assert!(steam.is_unreadable && !steam.is_set);
    let view = save(&depot, &session, &[("steam_api_key", "typed-again")]).await;
    let steam = field(&view, "steam_api_key");
    assert!(!steam.is_unreadable && steam.is_set);
}

#[tokio::test]
async fn without_a_key_secrets_are_refused_and_the_rest_saves() {
    let (mut depot, _) = depot(&[], None).await;
    let data = tempfile::tempdir().unwrap();
    std::fs::write(data.path().join(KEY_FILE), "damaged").unwrap();
    let mut config = depot.state.config.clone();
    config.data_dir = data.path().to_owned();
    depot.state = AppState::new(depot.state.pool.clone(), config, AccessMode::Lan, None);
    let session = depot.sign_in().await;
    save(&depot, &session, &[("log_level", "debug")]).await;
    let (status, text) = call(
        &depot,
        &session,
        Method::PUT,
        VALUES,
        Some(&changes(&[("steam_api_key", "fake-steam-key")])),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(!text.contains("fake-steam-key"));

    // The page shows this message as it is, since it is in its language.
    let mut request = admin_request(
        Method::PUT,
        VALUES,
        &session,
        Some(&changes(&[("steam_api_key", "fake-steam-key")])),
    );
    request
        .headers_mut()
        .insert(header::ACCEPT_LANGUAGE, "fr".parse().unwrap());
    let refused = depot.send(request).await;
    assert_eq!(refused.headers()[header::CONTENT_LANGUAGE], "fr");
}

#[tokio::test]
async fn public_mode_waits_for_a_certificate_or_a_proxy() {
    let (depot, session) = depot(&[], None).await;
    let public = json!({ "name": "Attic", "access_mode": "public" });
    let uri = "/api/v1/admin/settings";
    let (status, _) = call(&depot, &session, Method::PUT, uri, Some(&public)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    save(&depot, &session, &[("trusted_proxy", "172.18.0.2")]).await;
    let (status, _) = call(&depot, &session, Method::PUT, uri, Some(&public)).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn the_checklist_follows_the_settings() {
    let (depot, session) = depot(&[], None).await;
    let uri = "/api/v1/admin/setup";
    let (_, text) = call(&depot, &session, Method::GET, uri, None).await;
    let list: SetupChecklist = serde_json::from_str(&text).unwrap();
    assert!(list.steps.iter().all(|step| !step.is_done) && !list.is_done && !list.is_hidden);
    assert!(!list.has_storage_folder);

    // A backup folder that is not there, such as one not mounted in Docker.
    save(
        &depot,
        &session,
        &[
            ("backup_dir", "/absent/backups"),
            ("storage_paths", "/games"),
        ],
    )
    .await;
    let (_, text) = call(&depot, &session, Method::GET, uri, None).await;
    let list: SetupChecklist = serde_json::from_str(&text).unwrap();
    assert!(list.steps.iter().all(|step| !step.is_done) && list.has_storage_folder);

    let backups = tempfile::tempdir().unwrap();
    save(
        &depot,
        &session,
        &[
            ("public_url", "https://192.168.1.20:8787"),
            ("backup_dir", backups.path().to_str().unwrap()),
        ],
    )
    .await;
    new_key(&depot, &session, "robin").await;
    let hide = json!({ "is_hidden": true });
    let (_, text) = call(&depot, &session, Method::PUT, uri, Some(&hide)).await;
    let list: SetupChecklist = serde_json::from_str(&text).unwrap();
    let done: Vec<ChecklistStep> = list
        .steps
        .iter()
        .filter(|step| step.is_done)
        .map(|step| step.step)
        .collect();
    assert_eq!(
        done,
        [
            ChecklistStep::PublicAddress,
            ChecklistStep::Backups,
            ChecklistStep::People
        ]
    );
    assert!(list.is_hidden && !list.is_done);
    let show = json!({ "is_hidden": false });
    let (_, text) = call(&depot, &session, Method::PUT, uri, Some(&show)).await;
    assert!(
        !serde_json::from_str::<SetupChecklist>(&text)
            .unwrap()
            .is_hidden
    );
}

#[tokio::test]
async fn a_restart_asks_first_while_something_runs() {
    let (depot, session) = depot(&[], None).await;
    let uri = "/api/v1/admin/restart";
    let download = depot.state.run.begin_download();
    let (_, text) = call(&depot, &session, Method::GET, "/api/v1/admin/run", None).await;
    let run: DepotRun = serde_json::from_str(&text).unwrap();
    assert_eq!((run.number, run.active_downloads), (1, 1));
    let (status, _) = call(&depot, &session, Method::POST, uri, Some(&json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(!depot.state.run.is_restarting());
    let anyway = json!({ "even_if_busy": true });
    let (status, _) = call(&depot, &session, Method::POST, uri, Some(&anyway)).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert!(depot.state.run.is_restarting());
    drop(download);
    assert_eq!(depot.state.run.active_downloads(), 0);
}

/// The whole Depot, on a real port.
struct Live {
    url: String,
    started: mpsc::UnboundedReceiver<AppState>,
    shutdown: CancellationToken,
    server: tokio::task::JoinHandle<anyhow::Result<()>>,
    client: reqwest::Client,
    session: Session,
    _data: tempfile::TempDir,
}

impl Live {
    async fn new(patience: Duration, environment: &[(&str, &str)]) -> (Self, AppState) {
        let data = tempfile::tempdir().unwrap();
        // Free now; the Depot binds it again on every restart.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let address = format!("127.0.0.1:{port}");
        let mut pairs = vec![
            (config::BIND_ADDR, address.as_str()),
            (config::DATA_DIR, data.path().to_str().unwrap()),
        ];
        pairs.extend(environment);
        let environment: Environment = test_environment(&pairs);
        let pool = db::open(data.path()).await.unwrap();
        let hash = password::hash_password(OWNER_PASSWORD).unwrap();
        auth::set_owner(&pool, "owner", &hash).await.unwrap();
        pool.close().await;

        let shutdown = CancellationToken::new();
        let (sender, mut started) = mpsc::unbounded_channel();
        let server = tokio::spawn(server::run(server::Options {
            environment,
            logs: Arc::new(Logs::default()),
            shutdown: shutdown.clone(),
            patience,
            started: Some(sender),
        }));
        let state = next(&mut started).await;
        let mut live = Self {
            url: format!("https://{address}"),
            started,
            shutdown,
            server,
            client: reqwest::Client::builder()
                .tls_danger_accept_invalid_certs(true)
                .timeout(Duration::from_secs(20))
                .build()
                .unwrap(),
            session: Session::default(),
            _data: data,
        };
        live.sign_in().await;
        (live, state)
    }

    async fn sign_in(&mut self) {
        let response = self
            .client
            .post(format!("{}/api/v1/admin/session", self.url))
            .json(&json!({ "username": "owner", "password": OWNER_PASSWORD }))
            .send()
            .await
            .unwrap();
        let cookie = response.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        let session: AdminSession = response.json().await.unwrap();
        self.session = (cookie, session.csrf_token);
    }

    async fn ask(&self, method: Method, uri: &str, value: Option<Value>) -> reqwest::Response {
        let mut request = self
            .client
            .request(method, format!("{}/api/v1/admin/{uri}", self.url))
            .header(header::COOKIE, &self.session.0)
            .header(auth::CSRF_HEADER, &self.session.1);
        if let Some(value) = value {
            request = request.json(&value);
        }
        request.send().await.unwrap()
    }

    async fn restart(&mut self) -> AppState {
        let response = self.ask(Method::POST, "restart", Some(json!({}))).await;
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        next(&mut self.started).await
    }

    async fn stop(self) {
        self.shutdown.cancel();
        tokio::time::timeout(Duration::from_secs(30), self.server)
            .await
            .expect("the Depot stops")
            .unwrap()
            .unwrap();
    }
}

async fn next(started: &mut mpsc::UnboundedReceiver<AppState>) -> AppState {
    tokio::time::timeout(Duration::from_secs(40), started.recv())
        .await
        .expect("the Depot starts in time")
        .expect("the Depot runs")
}

/// Waits for the settings of `state`'s run to be remembered as working.
async fn remembered(state: &AppState) -> AccessMode {
    for _ in 0..100 {
        if let Some(mode) = store::working_access_mode(&state.pool).await.unwrap()
            && mode == state.access_mode
        {
            return mode;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the settings were not remembered");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_applies_settings_on_the_same_port() {
    let (mut live, first) = Live::new(Duration::from_secs(60), &[]).await;
    remembered(&first).await;
    let response = live
        .ask(
            Method::PUT,
            "settings/values",
            Some(changes(&[
                ("public_url", "https://depot.example.org"),
                ("steam_api_key", "fake-steam-key"),
            ])),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let run: DepotRun = live
        .ask(Method::GET, "run", None)
        .await
        .json()
        .await
        .unwrap();
    assert!(run.needs_restart);

    let second = live.restart().await;
    // The first run is over: no worker of it is left beside the new ones.
    for _ in 0..100 {
        if first.holders() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(first.holders(), 1);
    assert!(second.holders() > 5);
    assert_eq!(
        second.config.public_url.as_deref(),
        Some("https://depot.example.org")
    );
    assert_eq!(
        second.config.sources.steam.as_ref().unwrap().expose(),
        "fake-steam-key"
    );
    // The owner is still signed in, on the same address.
    let run: DepotRun = live
        .ask(Method::GET, "run", None)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(run.number, 2);
    assert!(!run.needs_restart && !run.is_restarting && run.confirm_before.is_none());
    assert!(second.run.started_with.problems.is_empty());

    // Saved by hand or by a newer Depot, wrong: only its feature is off.
    sqlx::query("UPDATE setting_values SET plain_value = 'nonsense' WHERE name = 'public_url'")
        .execute(&second.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO setting_values (stage, name, plain_value, updated_at)
         VALUES ('saved', 'import_dir', '/proc/patina/import', 0)",
    )
    .execute(&second.pool)
    .await
    .unwrap();
    let third = live.restart().await;
    assert_eq!(third.run.number, 3);
    assert_eq!(third.config.public_url, None);
    assert!(third.config.import.is_none());
    assert!(third.config.sources.steam.is_some());
    assert_eq!(
        third.run.started_with.problems,
        vec![
            StartProblem::LeftOut(vec!["public_url"]),
            StartProblem::ImportFolderUnusable
        ]
    );
    let response = live.ask(Method::GET, "settings/values", None).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "the owner can correct it"
    );
    live.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_access_change_nobody_confirms_is_undone() {
    let (mut live, first) = Live::new(Duration::from_secs(2), &[]).await;
    remembered(&first).await;
    let request = json!({ "name": "Attic", "access_mode": "tailscale" });
    let saved = live.ask(Method::PUT, "settings", Some(request)).await;
    assert_eq!(saved.status(), StatusCode::OK);
    let second = live.restart().await;
    assert_eq!(second.access_mode, AccessMode::Tailscale);
    assert!(second.run.confirm_before().is_some());
    // The owner never comes.
    let third = next(&mut live.started).await;
    assert_eq!(third.access_mode, AccessMode::Lan);
    assert_eq!(
        third.run.started_with.problems,
        vec![StartProblem::Undone(vec!["access_mode"])]
    );
    let settings: DepotSettings = live
        .ask(Method::GET, "settings", None)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(settings.access_mode, AccessMode::Lan);
    assert_eq!(settings.name, "Attic");
    live.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_access_change_the_owner_confirms_stays() {
    let (mut live, first) = Live::new(Duration::from_secs(60), &[]).await;
    remembered(&first).await;
    let request = json!({ "name": "Attic", "access_mode": "tailscale" });
    live.ask(Method::PUT, "settings", Some(request)).await;
    let second = live.restart().await;
    let run: DepotRun = live
        .ask(Method::GET, "run", None)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(run.confirm_before, None, "asking was enough");
    assert_eq!(remembered(&second).await, AccessMode::Tailscale);
    live.stop().await;
}

/// The way a proxy is set up: it already sends plain http, which the Depot
/// cannot answer before it trusts that address.
#[tokio::test(flavor = "multi_thread")]
async fn a_proxy_is_seen_before_and_after_a_wrong_address_shuts_it_out() {
    let (mut live, first) = Live::new(Duration::from_secs(4), &[]).await;
    remembered(&first).await;
    let view = async |live: &Live| -> ProxiesView {
        live.ask(Method::GET, "settings/proxies", None)
            .await
            .json()
            .await
            .unwrap()
    };
    assert_eq!(view(&live).await, ProxiesView::default());

    let plain = reqwest::Client::new();
    let url = format!("{}/api/v1/health", live.url.replace("https", "http"));
    let unmarked = plain.get(&url).send().await;
    assert!(unmarked.is_err());
    assert!(
        view(&live).await.seen.is_empty(),
        "a mistyped address is no proxy"
    );
    let passed_on = || {
        plain
            .get(&url)
            .header("x-forwarded-for", "203.0.113.7")
            .send()
    };
    assert!(passed_on().await.is_err());
    let seen = view(&live).await;
    assert_eq!(seen.seen.len(), 1);
    assert_eq!(seen.seen[0].address, "127.0.0.1");
    assert_eq!(seen.this_page, None);

    // A wrong address: the proxy is refused, and told why.
    let wrong = changes(&[("trusted_proxy", "172.18.0.2")]);
    let saved = live.ask(Method::PUT, "settings/values", Some(wrong)).await;
    assert_eq!(saved.status(), StatusCode::OK);
    live.ask(Method::POST, "restart", Some(json!({}))).await;
    next(&mut live.started).await;
    let refused = passed_on().await.unwrap();
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let refused: patina_core::api::ApiErrorBody = refused.json().await.unwrap();
    assert_eq!(refused.code, ApiErrorCode::Forbidden);
    assert!(refused.message.contains("through its proxy"));

    // Nobody can come, so it goes back, and still knows the right address.
    let third = next(&mut live.started).await;
    assert_eq!(
        third.run.started_with.problems,
        vec![StartProblem::Undone(vec!["trusted_proxy"])]
    );
    assert_eq!(view(&live).await.seen[0].address, "127.0.0.1");
    live.stop().await;
}

/// Public mode was remembered with a certificate that is gone since: nothing
/// the owner changed, and nothing undoing could mend.
#[tokio::test(flavor = "multi_thread")]
async fn a_lost_certificate_does_not_restart_the_depot_again_and_again() {
    let (mut live, first) = Live::new(Duration::from_secs(1), &[]).await;
    remembered(&first).await;
    let settings = db::Settings {
        access_mode: AccessMode::Public,
        ..db::load_settings(&first.pool).await.unwrap()
    };
    db::save_settings(&first.pool, &settings).await.unwrap();
    sqlx::query("UPDATE settings SET value = 'public' WHERE key = 'working_access_mode'")
        .execute(&first.pool)
        .await
        .unwrap();
    let second = live.restart().await;
    assert_eq!(second.access_mode, AccessMode::Lan);
    assert_eq!(
        second.run.started_with.problems,
        vec![StartProblem::PublicNeedsCertificate]
    );
    assert_eq!(second.run.confirm_before(), None);
    let again = tokio::time::timeout(Duration::from_secs(4), live.started.recv()).await;
    assert!(again.is_err(), "it started again by itself");
    // The certificate can come back: public stays what worked.
    assert_eq!(
        store::working_access_mode(&second.pool).await.unwrap(),
        Some(AccessMode::Public)
    );
    live.stop().await;
}

/// A proxy that worked is left out once the environment has a certificate.
#[tokio::test(flavor = "multi_thread")]
async fn a_proxy_that_is_not_used_is_not_undone() {
    let elsewhere = tempfile::tempdir().unwrap();
    crate::tls::ensure_self_signed(elsewhere.path()).unwrap();
    let folder = elsewhere.path().join(crate::tls::TLS_DIR);
    let [cert, key] = [0, 1].map(|index| folder.join(crate::tls::SELF_SIGNED_FILES[index]));
    let (mut live, first) = Live::new(
        Duration::from_secs(1),
        &[
            (config::TLS_CERT_FILE, cert.to_str().unwrap()),
            (config::TLS_KEY_FILE, key.to_str().unwrap()),
        ],
    )
    .await;
    remembered(&first).await;
    for stage in ["saved", "working"] {
        sqlx::query(
            "INSERT INTO setting_values (stage, name, plain_value, updated_at)
             VALUES (?, 'trusted_proxy', '172.18.0.2', 0)",
        )
        .bind(stage)
        .execute(&first.pool)
        .await
        .unwrap();
    }
    let second = live.restart().await;
    assert_eq!(
        second.run.started_with.problems,
        vec![StartProblem::LeftOut(vec!["trusted_proxy"])]
    );
    let again = tokio::time::timeout(Duration::from_secs(4), live.started.recv()).await;
    assert!(again.is_err(), "it started again by itself");
    let working = store::load(&second.pool, &second.run.vault, Stage::Working)
        .await
        .unwrap();
    assert!(working.values.has("trusted_proxy"), "what worked is kept");
    live.stop().await;
}

/// Something else is wrong for good: the confirmed access mode still counts.
#[tokio::test(flavor = "multi_thread")]
async fn a_confirmed_access_mode_is_remembered_beside_other_problems() {
    let (mut live, first) = Live::new(
        Duration::from_secs(60),
        &[(config::IMPORT_DIR, "/proc/patina/import")],
    )
    .await;
    assert_eq!(
        first.run.started_with.problems,
        vec![StartProblem::ImportFolderUnusable]
    );
    remembered(&first).await;
    let request = json!({ "name": "Attic", "access_mode": "tailscale" });
    live.ask(Method::PUT, "settings", Some(request)).await;
    let second = live.restart().await;
    // Asking for the restart below confirms it.
    live.ask(Method::GET, "run", None).await;
    assert_eq!(remembered(&second).await, AccessMode::Tailscale);
    let third = live.restart().await;
    assert_eq!(third.access_mode, AccessMode::Tailscale);
    assert_eq!(third.run.confirm_before(), None);
    assert_eq!(
        third.run.started_with.problems,
        vec![StartProblem::ImportFolderUnusable]
    );
    live.stop().await;
}

/// A backup of the run before is still being made when the next one starts.
#[tokio::test]
async fn two_runs_never_back_up_at_once() {
    let mut depot = Depot::new(AccessMode::Lan).await;
    let backups = tempfile::tempdir().unwrap();
    let mut config = depot.state.config.clone();
    config.backup = Some(config::BackupConfig {
        dir: backups.path().to_owned(),
        interval_hours: 24,
        keep: 7,
    });
    // A database in a file: the usual one in memory cannot be copied to a folder.
    let pool = db::open(&config.data_dir).await.unwrap();
    depot.state = AppState::new(pool, config, AccessMode::Lan, None);
    let count = || std::fs::read_dir(backups.path()).unwrap().count();

    let earlier = crate::backup::IN_PROGRESS.lock().await;
    let run = &depot.state.run;
    run.spawn_until_done(crate::health::run_backup_schedule(depot.state.clone()));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(count(), 0, "it waits");
    let config = &depot.state.config;
    crate::backup::create(&depot.state.pool, &config.data_dir, backups.path())
        .await
        .unwrap();
    drop(earlier);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(count(), 1, "the one just made is recent enough");
    run.stop_work(Duration::from_secs(5)).await;
}

#[tokio::test]
async fn a_broken_environment_is_named_whole() {
    let environment = test_environment(&[
        (config::BIND_ADDR, ""),
        (config::DATA_DIR, ""),
        (config::BACKUP_DIR, "relative"),
    ]);
    let error = server::run(server::Options {
        environment,
        logs: Arc::new(Logs::default()),
        shutdown: CancellationToken::new(),
        patience: Duration::from_secs(1),
        started: None,
    })
    .await
    .unwrap_err()
    .to_string();
    for variable in [config::BIND_ADDR, config::DATA_DIR, config::BACKUP_DIR] {
        assert!(error.contains(variable), "{error}");
    }
}

#[tokio::test]
async fn games_in_the_old_folder_stay_when_imports_go_elsewhere() {
    let environment = [
        (config::STORAGE_PATHS, "/games"),
        (config::IMPORT_DIR, "/import"),
    ];
    let (depot, session) = depot(&environment, None).await;
    let new = tempfile::tempdir().unwrap();
    let change = |folder: &str| {
        let folder = new.path().join(folder).display().to_string();
        json!({ "changes": [{ "name": "released_dir", "value": folder }] })
    };
    let saved = |view: SettingsView| {
        let mut fields = view.settings.into_iter();
        fields
            .find(|field| field.name == "storage_paths")
            .unwrap()
            .value
    };
    // Nothing is in it: nothing to keep.
    let request = admin_request(Method::PUT, VALUES, &session, Some(&change("one")));
    let view = body::<SettingsView>(depot.send(request).await).await;
    assert_eq!(saved(view).as_deref(), Some("/games"));

    let old = new.path().join("one").display().to_string();
    sqlx::query!(
        "INSERT INTO games (id, title, platform, format, storage_path, folder, source_key, status,
             match_kind, added_at, updated_at)
         VALUES ('a', 'Patina Quest', 'pc', 'native', ?, 'pc/native/a', 'a', 'ready', 'manual', 1, 1)",
        old
    )
    .execute(&depot.state.pool)
    .await
    .unwrap();
    let request = admin_request(Method::PUT, VALUES, &session, Some(&change("two")));
    let view = body::<SettingsView>(depot.send(request).await).await;
    assert_eq!(saved(view), Some(format!("/games\n{old}")));
}
