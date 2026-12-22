//! `/api/v1/admin/setup`: the checklist for a new Depot. It follows the
//! saved settings, so a step is done as soon as it is saved.

use std::path::Path;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use patina_core::depot_settings::{
    ChecklistStep, ChecklistStepStatus, SettingService, SetupChecklist, UpdateSetup,
};

use super::settings::Private;
use crate::auth::Owner;
use crate::diagnostics::{can_write, is_loopback};
use crate::error::ApiResult;
use crate::settings::store::{self, Stage};
use crate::settings::{self, catalogue, view};
use crate::state::AppState;

const HIDDEN_KEY: &str = "setup_hidden";

pub fn router() -> Router<AppState> {
    Router::new().route("/setup", get(read).put(update))
}

/// A chosen folder is not enough: in Docker, one that is not mounted does not
/// exist for the Depot, and no backup would ever be made. Blocking.
fn can_back_up(folder: &Path) -> bool {
    let has_backup = matches!(crate::backup::latest(folder), Ok(Some(_)));
    has_backup || (folder.is_dir() && can_write(folder))
}

async fn load(state: &AppState) -> ApiResult<SetupChecklist> {
    let saved = store::load(&state.pool, &state.run.vault, Stage::Saved).await?;
    let effective = settings::effective_values(&saved.values, &state.run.environment);
    let has_address = effective
        .get(catalogue::PUBLIC_URL)
        .and_then(|url| reqwest::Url::parse(url).ok())
        .and_then(|url| url.host_str().map(|host| !is_loopback(host)))
        .unwrap_or(false);
    let games = sqlx::query_scalar!(
        r#"SELECT 1 AS "found!: i64" FROM games WHERE kind = 'game' AND is_missing = 0 LIMIT 1"#
    )
    .fetch_optional(&state.pool)
    .await?;
    let people = sqlx::query_scalar!(
        r#"SELECT 1 AS "found!: i64" FROM client_keys WHERE revoked_at IS NULL LIMIT 1"#
    )
    .fetch_optional(&state.pool)
    .await?;
    let is_hidden = sqlx::query_scalar!("SELECT value FROM settings WHERE key = ?", HIDDEN_KEY)
        .fetch_optional(&state.pool)
        .await?
        .is_some();
    let has_storage_folder =
        effective.has(catalogue::STORAGE_PATHS) || effective.has(catalogue::IMPORT_DIR);
    let backup_dir = effective.get(catalogue::BACKUP_DIR).map(str::to_owned);
    let environment = state.run.environment.clone();
    let (has_service, has_backups) = tokio::task::spawn_blocking(move || {
        let has_service = SettingService::ALL
            .into_iter()
            .any(|service| view::is_configured(service, &saved.values, &environment));
        (
            has_service,
            backup_dir.is_some_and(|dir| can_back_up(Path::new(&dir))),
        )
    })
    .await?;
    let step = |step, is_done| ChecklistStepStatus {
        step,
        is_done,
        is_optional: step == ChecklistStep::Services,
    };
    let steps = vec![
        step(ChecklistStep::PublicAddress, has_address),
        step(ChecklistStep::Games, games.is_some()),
        step(ChecklistStep::Backups, has_backups),
        step(ChecklistStep::People, people.is_some()),
        step(ChecklistStep::Services, has_service),
    ];
    Ok(SetupChecklist {
        is_done: steps.iter().all(|step| step.is_done || step.is_optional),
        steps,
        has_storage_folder,
        is_hidden,
    })
}

async fn read(State(state): State<AppState>, _owner: Owner) -> ApiResult<Json<SetupChecklist>> {
    Ok(Json(load(&state).await?))
}

async fn update(
    State(state): State<AppState>,
    _owner: Owner,
    Private(request): Private<UpdateSetup>,
) -> ApiResult<Json<SetupChecklist>> {
    if request.is_hidden {
        sqlx::query!(
            "INSERT INTO settings (key, value) VALUES (?, 'true') ON CONFLICT (key) DO NOTHING",
            HIDDEN_KEY
        )
        .execute(&state.pool)
        .await?;
    } else {
        sqlx::query!("DELETE FROM settings WHERE key = ?", HIDDEN_KEY)
            .execute(&state.pool)
            .await?;
    }
    Ok(Json(load(&state).await?))
}
