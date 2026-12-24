//! `/api/v1/admin`: settings saved in the page, service tests and restart.
//! Owner only, and no answer ever holds a secret.

use std::net::SocketAddr;
use std::time::Instant;

use axum::extract::{ConnectInfo, FromRequest, Path, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use patina_core::api::ApiErrorCode;
use patina_core::depot_settings::{
    DepotRun, OwnerStatus, ProxiesView, RestartRequest, ServiceTestResult, SettingChange,
    SettingService, SettingsErrorBody, SettingsView, TestServiceRequest, UpdateSettingValues,
};
use serde::de::DeserializeOwned;

use crate::access;
use crate::auth::Owner;
use crate::config;
use crate::error::{ApiError, ApiResult};
use crate::i18n::{Argument, Locale, translate};
use crate::proxies;
use crate::service_tests;
use crate::settings::store::{self, SaveError, Stage};
use crate::settings::{self, ChangeError, Problem, catalogue, merged, view};
use crate::state::AppState;

/// One budget for the owner: there is only one.
pub(crate) const OWNER_BUDGET: i64 = 0;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/owner", get(owner_status))
        .route("/settings/values", get(read).put(update))
        .route("/settings/proxies", get(seen_proxies))
        .route("/settings/values/{name}", delete(clear))
        .route("/settings/services/{service}/test", post(test_service))
        .route("/run", get(current_run))
        .route("/restart", post(restart))
}

pub(crate) fn locale(headers: &HeaderMap) -> Locale {
    Locale::from_accept_language(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    )
}

/// A JSON body whose refusal never repeats what was sent: serde's own
/// message would, and the body can hold a secret.
pub(crate) struct Private<T>(pub T);

impl<T: DeserializeOwned> FromRequest<AppState> for Private<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &AppState) -> Result<Self, ApiError> {
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(_) => Err(ApiError::InvalidInput(
                "The Depot could not read this request.".to_owned(),
            )),
        }
    }
}

pub enum SettingsError {
    Api(ApiError),
    Problems(SettingsErrorBody),
}

impl<E: Into<ApiError>> From<E> for SettingsError {
    fn from(error: E) -> Self {
        Self::Api(error.into())
    }
}

impl IntoResponse for SettingsError {
    fn into_response(self) -> Response {
        match self {
            Self::Api(error) => error.into_response(),
            Self::Problems(body) => (StatusCode::UNPROCESSABLE_ENTITY, Json(body)).into_response(),
        }
    }
}

fn refused(problems: &[Problem], locale: Locale) -> SettingsError {
    let problems: Vec<_> = problems
        .iter()
        .map(|problem| view::describe(problem, locale))
        .collect();
    SettingsError::Problems(SettingsErrorBody {
        code: ApiErrorCode::InvalidInput,
        message: problems
            .first()
            .map(|problem| problem.message.clone())
            .unwrap_or_default(),
        problems,
    })
}

fn change_error(error: ChangeError, locale: Locale) -> SettingsError {
    match error {
        ChangeError::UnknownName(name) => {
            // A name typed by hand, or a secret in the wrong field.
            let shown: String = name
                .chars()
                .filter(|character| character.is_ascii_lowercase() || *character == '_')
                .take(40)
                .collect();
            SettingsError::Api(
                ApiError::InvalidInput(translate(
                    locale,
                    "setting-error-unknown",
                    &[("name", Argument::Text(&shown))],
                ))
                .worded_in(locale),
            )
        }
        ChangeError::OtherService => SettingsError::Api(
            ApiError::InvalidInput(translate(locale, "setting-error-other-service", &[]))
                .worded_in(locale),
        ),
        ChangeError::Problems(problems) => refused(&problems, locale),
    }
}

async fn owner_status(State(state): State<AppState>) -> ApiResult<Json<OwnerStatus>> {
    let has_owner = sqlx::query_scalar!(r#"SELECT 1 AS "found!: i64" FROM owner"#)
        .fetch_optional(&state.pool)
        .await?
        .is_some();
    Ok(Json(OwnerStatus { has_owner }))
}

async fn load_view(state: &AppState, locale: Locale) -> ApiResult<SettingsView> {
    let saved = store::load(&state.pool, &state.run.vault, Stage::Saved).await?;
    let state = state.clone();
    // Reads the files the environment names.
    Ok(tokio::task::spawn_blocking(move || {
        view::view(
            &saved,
            &state.run.environment,
            &state.run.started_with.effective,
            locale,
        )
    })
    .await?)
}

async fn read(
    State(state): State<AppState>,
    _owner: Owner,
    headers: HeaderMap,
) -> ApiResult<Json<SettingsView>> {
    Ok(Json(load_view(&state, locale(&headers)).await?))
}

/// Read before the owner chooses which proxy to trust.
async fn seen_proxies(
    State(state): State<AppState>,
    _owner: Owner,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Json<ProxiesView> {
    Json(ProxiesView {
        seen: state.run.proxies.list(),
        this_page: proxies::is_forwarded(&headers)
            .then(|| access::canonical(peer.ip()).to_string()),
    })
}

async fn update(
    State(state): State<AppState>,
    _owner: Owner,
    headers: HeaderMap,
    Private(request): Private<UpdateSettingValues>,
) -> Result<Json<SettingsView>, SettingsError> {
    let locale = locale(&headers);
    change(&state, request.changes, locale).await?;
    Ok(Json(load_view(&state, locale).await?))
}

async fn clear(
    State(state): State<AppState>,
    _owner: Owner,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Result<Json<SettingsView>, SettingsError> {
    let locale = locale(&headers);
    if catalogue::find(&name).is_none() {
        return Err(ApiError::NotFound.into());
    }
    change(&state, vec![SettingChange { name, value: None }], locale).await?;
    Ok(Json(load_view(&state, locale).await?))
}

/// Games in the folder imports went to until now stay in the library: that
/// folder becomes a storage folder.
async fn keep_old_library(
    state: &AppState,
    before: &settings::Values,
    changes: &mut settings::Changes,
) -> Result<(), sqlx::Error> {
    let environment = &state.run.environment;
    let Some(old) = settings::left_library(before, changes, environment) else {
        return Ok(());
    };
    let Some(old) = old.to_str() else {
        return Ok(());
    };
    let games = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM games WHERE storage_path = ? AND is_missing = 0"#,
        old
    )
    .fetch_one(&state.pool)
    .await?;
    if games > 0 {
        settings::keep_folder(before, changes, environment, old);
    }
    Ok(())
}

/// Checks and saves every change, or none.
async fn change(
    state: &AppState,
    changes: Vec<SettingChange>,
    locale: Locale,
) -> Result<(), SettingsError> {
    let _saving = state.run.saving.lock().await;
    let saved = store::load(&state.pool, &state.run.vault, Stage::Saved).await?;
    let environment = state.run.environment.clone();
    let before = saved.values.clone();
    let checked = tokio::task::spawn_blocking(move || {
        settings::check_change(&saved.values, &changes, &environment)
    })
    .await?;
    let mut changes = checked.map_err(|error| change_error(error, locale))?;
    keep_old_library(state, &before, &mut changes).await?;
    let secrets: Vec<String> = changes
        .iter()
        .filter(|(definition, _)| definition.is_secret())
        .filter_map(|(_, value)| value.clone())
        .collect();
    let no_key = || {
        SettingsError::Api(
            ApiError::Conflict(translate(locale, "setting-error-no-key", &[])).worded_in(locale),
        )
    };
    if !secrets.is_empty() && !state.run.vault.has_key() {
        return Err(no_key());
    }
    // Before they are saved, so nothing about saving can log them.
    state.run.logs.hide(
        secrets
            .iter()
            .flat_map(|secret| secret.lines())
            .map(str::to_owned),
    );
    store::save(&state.pool, &state.run.vault, &changes)
        .await
        .map_err(|error| match error {
            SaveError::Database(error) => SettingsError::from(error),
            SaveError::Vault(_) => no_key(),
        })?;
    let names: Vec<_> = changes
        .iter()
        .map(|(definition, _)| definition.name)
        .collect();
    tracing::info!(names = names.join(", "), "settings saved");
    Ok(())
}

/// Tests a service with the saved values, and typed ones over them. Typed
/// values are used once: neither saved nor logged. A saved secret goes only
/// to the server it was saved for.
async fn test_service(
    State(state): State<AppState>,
    _owner: Owner,
    headers: HeaderMap,
    Path(service): Path<String>,
    Private(request): Private<TestServiceRequest>,
) -> Result<Json<ServiceTestResult>, SettingsError> {
    let locale = locale(&headers);
    let service = SettingService::parse(&service).ok_or(ApiError::NotFound)?;
    state
        .run
        .tests
        .take(OWNER_BUDGET, Instant::now())
        .map_err(ApiError::RateLimited)?;
    let saved = store::load(&state.pool, &state.run.vault, Stage::Saved).await?;
    let environment = state.run.environment.clone();
    let config = tokio::task::spawn_blocking(move || {
        let values =
            settings::values_for_test(service, &saved.values, &request.values, &environment)?;
        let lookup = merged(&values, &environment);
        config::read_service(service, &lookup)
            .map_err(|error| ChangeError::Problems(settings::problems_in(&error, &lookup)))
    })
    .await?
    .map_err(|error| change_error(error, locale))?;
    let test_url = state.config.sources.test_url.as_deref();
    let tested = service_tests::test(service, config, test_url).await;
    tracing::info!(service = service.as_str(), outcome = ?tested.outcome, "service tested");
    Ok(Json(service_tests::result(service, tested, locale)))
}

/// Whether anything saved differs from what this run started with.
async fn needs_restart(state: &AppState) -> ApiResult<bool> {
    let saved = store::load(&state.pool, &state.run.vault, Stage::Saved).await?;
    let mode = crate::db::load_settings(&state.pool).await?.access_mode;
    let started_with = &state.run.started_with;
    let now = settings::effective_values(&saved.values, &state.run.environment);
    Ok(mode != started_with.access_mode || now != started_with.effective)
}

async fn current_run(State(state): State<AppState>, _owner: Owner) -> ApiResult<Json<DepotRun>> {
    let run = &state.run;
    Ok(Json(DepotRun {
        number: run.number,
        started_at: run.started_at,
        version: env!("CARGO_PKG_VERSION").to_owned(),
        needs_restart: needs_restart(&state).await?,
        active_downloads: run.active_downloads(),
        active_imports: run.active_imports(),
        active_uploads: run.active_uploads(),
        is_restarting: run.is_restarting(),
        confirm_before: run.confirm_before(),
    }))
}

async fn restart(
    State(state): State<AppState>,
    _owner: Owner,
    Private(request): Private<RestartRequest>,
) -> ApiResult<StatusCode> {
    let run = &state.run;
    let is_busy =
        run.active_downloads() > 0 || run.active_imports() > 0 || run.active_uploads() > 0;
    if is_busy && !request.even_if_busy {
        return Err(ApiError::Conflict(
            "A download, an upload or an import is running. Wait for it, or restart anyway."
                .to_owned(),
        ));
    }
    tracing::info!("the owner asked for a restart");
    run.ask_restart();
    Ok(StatusCode::ACCEPTED)
}
