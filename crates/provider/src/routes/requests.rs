//! Request endpoints: the launcher's under a client key, the owner's under
//! `/admin` with a session.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use patina_core::acquisition::{AcquisitionStatus, AddMagnet, GrabRelease, ReleaseCandidate};
use patina_core::requests::{
    AdminRequest, CreateRequest, DeclineRequest, DepotRequest, FulfilRequest, OpenRequest,
};
use serde::Deserialize;

use crate::auth::{Client, Owner};
use crate::error::{ApiError, ApiResult};
use crate::requests;
use crate::state::AppState;

pub fn client_router() -> Router<AppState> {
    Router::new()
        .route("/requests", get(list).post(create))
        .route("/requests/open", get(open))
        .route("/requests/{request_id}", delete(withdraw))
}

pub fn admin_router() -> Router<AppState> {
    Router::new()
        .route("/requests", get(list_all))
        .route("/requests/magnet", post(add_magnet))
        .route("/requests/{request_id}/approve", post(approve))
        .route("/requests/{request_id}/decline", post(decline))
        .route("/requests/{request_id}/fulfil", post(fulfil))
        .route("/requests/{request_id}/releases", get(releases))
        .route("/requests/{request_id}/search", post(search))
        .route("/requests/{request_id}/grab", post(grab))
        .route("/acquisition", get(acquisition_status))
}

async fn list(State(state): State<AppState>, client: Client) -> ApiResult<Json<Vec<DepotRequest>>> {
    Ok(Json(requests::for_user(&state.pool, client.user_id).await?))
}

/// The request as the person now follows it: `201` either way, so a double
/// click never asks twice.
async fn create(
    State(state): State<AppState>,
    client: Client,
    Json(body): Json<CreateRequest>,
) -> ApiResult<(StatusCode, Json<DepotRequest>)> {
    let id = requests::create(&state.pool, client.user_id, &body).await?;
    let followed = requests::for_user(&state.pool, client.user_id).await?;
    let request = followed
        .into_iter()
        .find(|request| request.id == id)
        .ok_or(ApiError::Internal)?;
    Ok((StatusCode::CREATED, Json(request)))
}

#[derive(Deserialize)]
struct OpenQuery {
    catalog_key: String,
}

async fn open(
    State(state): State<AppState>,
    _client: Client,
    Query(query): Query<OpenQuery>,
) -> ApiResult<Json<Option<OpenRequest>>> {
    Ok(Json(
        requests::open_for(&state.pool, &query.catalog_key).await?,
    ))
}

async fn withdraw(
    State(state): State<AppState>,
    client: Client,
    Path(request_id): Path<i64>,
) -> ApiResult<StatusCode> {
    requests::withdraw(&state.pool, client.user_id, request_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_all(
    State(state): State<AppState>,
    _owner: Owner,
) -> ApiResult<Json<Vec<AdminRequest>>> {
    Ok(Json(requests::for_owner(&state.pool).await?))
}

async fn add_magnet(
    State(state): State<AppState>,
    _owner: Owner,
    headers: HeaderMap,
    Json(body): Json<AddMagnet>,
) -> ApiResult<StatusCode> {
    let _grabbing = state
        .run
        .begin_grab()
        .map_err(|refused| refused.worded_in(super::settings::locale(&headers)))?;
    crate::acquire::pipeline::add_magnet(&state, &body).await?;
    Ok(StatusCode::CREATED)
}

async fn approve(
    State(state): State<AppState>,
    _owner: Owner,
    Path(request_id): Path<i64>,
) -> ApiResult<StatusCode> {
    requests::approve(&state.pool, request_id).await?;
    crate::live::request_changed(&state, request_id).await;
    crate::acquire::pipeline::start(&state, request_id).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn decline(
    State(state): State<AppState>,
    _owner: Owner,
    Path(request_id): Path<i64>,
    Json(body): Json<DeclineRequest>,
) -> ApiResult<StatusCode> {
    requests::decline(&state.pool, request_id, body.reason.as_deref()).await?;
    crate::live::request_changed(&state, request_id).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn fulfil(
    State(state): State<AppState>,
    _owner: Owner,
    Path(request_id): Path<i64>,
    Json(body): Json<FulfilRequest>,
) -> ApiResult<StatusCode> {
    requests::fulfil(&state.pool, request_id, body.game_id.as_deref()).await?;
    crate::live::request_changed(&state, request_id).await;
    // Followers were given the game.
    crate::live::library_changed(&state);
    crate::live::feed_changed(&state);
    Ok(StatusCode::NO_CONTENT)
}

async fn acquisition_status(
    State(state): State<AppState>,
    _owner: Owner,
) -> Json<AcquisitionStatus> {
    Json(match &state.acquisition {
        Some(acquisition) => acquisition.status(),
        None => crate::acquire::pipeline::disabled_status(&state),
    })
}

async fn releases(
    State(state): State<AppState>,
    _owner: Owner,
    Path(request_id): Path<i64>,
) -> ApiResult<Json<Vec<ReleaseCandidate>>> {
    Ok(Json(
        crate::acquire::pipeline::candidates(&state.pool, request_id).await?,
    ))
}

async fn search(
    State(state): State<AppState>,
    _owner: Owner,
    Path(request_id): Path<i64>,
) -> ApiResult<StatusCode> {
    crate::acquire::pipeline::search_now(&state, request_id).await?;
    Ok(StatusCode::ACCEPTED)
}

async fn grab(
    State(state): State<AppState>,
    _owner: Owner,
    Path(request_id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<GrabRelease>,
) -> ApiResult<StatusCode> {
    let _grabbing = state
        .run
        .begin_grab()
        .map_err(|refused| refused.worded_in(super::settings::locale(&headers)))?;
    crate::acquire::pipeline::grab_by_owner(&state, request_id, body.release_id).await?;
    Ok(StatusCode::ACCEPTED)
}
