//! Group events: scheduled game nights with answers, a reminder before the
//! start and a call when it starts. Only the group's members see them.

use std::collections::HashMap;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Json, Router};
use patina_core::events::LiveEvent;
use patina_core::feed::PersonRef;
use patina_core::groups::{
    EVENT_REMINDER_SECONDS, GroupEvent, GroupRole, MAX_UPCOMING_EVENTS, NewGroupEvent, Rsvp,
    RsvpUpdate, is_valid_event,
};
use patina_core::social::PresenceGame;
use sqlx::SqlitePool;

use super::groups::{group_changed, member_role, names, person};
use super::social::invalid;
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::live::Audience;
use crate::state::AppState;

/// Events listed at once across the viewer's groups.
const MAX_LISTED_EVENTS: i64 = 100;
const SECONDS_PER_MINUTE: i64 = 60;
/// A start missed by more than this (the Depot was down) is not announced late.
const START_GRACE_SECONDS: i64 = 10 * 60;
const SWEEP_INTERVAL: Duration = Duration::from_secs(30);

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/social/events", get(upcoming))
        .route(
            "/social/groups/{group_id}/events",
            get(group_events).post(create_event),
        )
        .route(
            "/social/events/{event_id}",
            put(update_event).delete(delete_event),
        )
        .route("/social/events/{event_id}/rsvp", put(answer))
}

struct EventRow {
    id: i64,
    group_id: i64,
    group_name: String,
    created_by: i64,
    title: String,
    game_key: Option<String>,
    game_title: Option<String>,
    game_platform: Option<String>,
    starts_at: i64,
    duration_minutes: i64,
    my_role: String,
}

/// Upcoming events of the viewer's groups, or of one group, soonest first.
async fn events_for(
    pool: &SqlitePool,
    viewer: i64,
    group_id: Option<i64>,
) -> ApiResult<Vec<GroupEvent>> {
    let now = now_seconds();
    let rows = sqlx::query_as!(
        EventRow,
        r#"SELECT e.id AS "id!", e.group_id, g.name AS group_name, e.created_by, e.title,
                  e.game_key, e.game_title, e.game_platform, e.starts_at, e.duration_minutes,
                  m.role AS my_role
           FROM group_events e
           JOIN groups g ON g.id = e.group_id
           JOIN group_members m ON m.group_id = e.group_id AND m.user_id = ?1
           WHERE e.starts_at + e.duration_minutes * 60 > ?2 AND (?3 IS NULL OR e.group_id = ?3)
           ORDER BY e.starts_at LIMIT ?4"#,
        viewer,
        now,
        group_id,
        MAX_LISTED_EVENTS
    )
    .fetch_all(pool)
    .await?;
    let names = names(pool).await?;
    let mut events = Vec::with_capacity(rows.len());
    for row in rows {
        events.push(build(pool, &names, viewer, row).await?);
    }
    Ok(events)
}

async fn build(
    pool: &SqlitePool,
    names: &HashMap<i64, String>,
    viewer: i64,
    row: EventRow,
) -> ApiResult<GroupEvent> {
    let answers = sqlx::query!(
        "SELECT r.user_id, r.rsvp FROM group_event_rsvps r
         JOIN group_members m ON m.group_id = ? AND m.user_id = r.user_id
         WHERE r.event_id = ? ORDER BY r.answered_at",
        row.group_id,
        row.id
    )
    .fetch_all(pool)
    .await?;
    let (mut going, mut maybe, mut not_going, mut my_rsvp) = (Vec::new(), Vec::new(), 0, None);
    for answer in answers {
        let Some(rsvp) = Rsvp::parse(&answer.rsvp) else {
            continue;
        };
        if answer.user_id == viewer {
            my_rsvp = Some(rsvp);
        }
        let Some(who) = person(names, answer.user_id) else {
            continue;
        };
        match rsvp {
            Rsvp::Going => going.push(who),
            Rsvp::Maybe => maybe.push(who),
            Rsvp::NotGoing => not_going += 1,
        }
    }
    let game = match (row.game_key, row.game_title, row.game_platform) {
        (Some(game_key), Some(title), Some(platform)) => Some(PresenceGame {
            game_key,
            title,
            platform,
        }),
        _ => None,
    };
    let can_moderate = GroupRole::parse(&row.my_role).is_some_and(GroupRole::can_moderate);
    Ok(GroupEvent {
        id: row.id,
        group_id: row.group_id,
        group_name: row.group_name,
        title: row.title,
        game,
        starts_at: row.starts_at,
        duration_minutes: u32::try_from(row.duration_minutes).unwrap_or(0),
        created_by: person(names, row.created_by).unwrap_or(PersonRef {
            id: row.created_by,
            display_name: String::new(),
        }),
        going,
        maybe,
        not_going,
        my_rsvp,
        can_edit: row.created_by == viewer || can_moderate,
    })
}

async fn upcoming(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<Vec<GroupEvent>>> {
    Ok(Json(events_for(&state.pool, client.user_id, None).await?))
}

async fn group_events(
    State(state): State<AppState>,
    client: Client,
    Path(group_id): Path<i64>,
) -> ApiResult<Json<Vec<GroupEvent>>> {
    member_role(&state.pool, group_id, client.user_id).await?;
    Ok(Json(
        events_for(&state.pool, client.user_id, Some(group_id)).await?,
    ))
}

async fn one_event(pool: &SqlitePool, viewer: i64, event_id: i64) -> ApiResult<GroupEvent> {
    let group_id = sqlx::query_scalar!("SELECT group_id FROM group_events WHERE id = ?", event_id)
        .fetch_optional(pool)
        .await?
        .ok_or(ApiError::NotFound)?;
    events_for(pool, viewer, Some(group_id))
        .await?
        .into_iter()
        .find(|event| event.id == event_id)
        .ok_or(ApiError::NotFound)
}

fn checked(event: &NewGroupEvent) -> ApiResult<()> {
    if !is_valid_event(event, now_seconds()) {
        return Err(invalid(
            "An event needs a one-line title, a start in the coming year and a length from 15 minutes to 12 hours.",
        ));
    }
    Ok(())
}

async fn create_event(
    State(state): State<AppState>,
    client: Client,
    Path(group_id): Path<i64>,
    Json(event): Json<NewGroupEvent>,
) -> ApiResult<(StatusCode, Json<GroupEvent>)> {
    let pool = &state.pool;
    member_role(pool, group_id, client.user_id).await?;
    checked(&event)?;
    let now = now_seconds();
    let upcoming = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM group_events WHERE group_id = ? AND starts_at > ?"#,
        group_id,
        now
    )
    .fetch_one(pool)
    .await?;
    if upcoming >= MAX_UPCOMING_EVENTS {
        return Err(ApiError::Conflict(format!(
            "A group plans {MAX_UPCOMING_EVENTS} events at most."
        )));
    }
    let title = event.title.trim();
    let game = event.game.as_ref();
    let (game_key, game_title, game_platform) = (
        game.map(|game| game.game_key.as_str()),
        game.map(|game| game.title.trim()),
        game.map(|game| game.platform.as_str()),
    );
    let mut transaction = pool.begin().await?;
    let event_id = sqlx::query_scalar!(
        r#"INSERT INTO group_events (group_id, created_by, title, game_key, game_title, game_platform,
               starts_at, duration_minutes, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
        group_id,
        client.user_id,
        title,
        game_key,
        game_title,
        game_platform,
        event.starts_at,
        event.duration_minutes,
        now
    )
    .fetch_one(&mut *transaction)
    .await?;
    sqlx::query!(
        "INSERT INTO group_event_rsvps (event_id, user_id, rsvp, answered_at) VALUES (?, ?, 'going', ?)",
        event_id,
        client.user_id,
        now
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    group_changed(&state, group_id, Some(client.user_id), false).await?;
    Ok((
        StatusCode::CREATED,
        Json(one_event(pool, client.user_id, event_id).await?),
    ))
}

/// The event's group, once the viewer may edit it: its creator or a moderator.
async fn editable(pool: &SqlitePool, viewer: i64, event_id: i64) -> ApiResult<(i64, i64)> {
    let row = sqlx::query!(
        "SELECT group_id, created_by, starts_at FROM group_events WHERE id = ?",
        event_id
    )
    .fetch_optional(pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    let role = member_role(pool, row.group_id, viewer).await?;
    if row.created_by != viewer && !role.can_moderate() {
        return Err(ApiError::NotYours);
    }
    Ok((row.group_id, row.starts_at))
}

async fn update_event(
    State(state): State<AppState>,
    client: Client,
    Path(event_id): Path<i64>,
    Json(event): Json<NewGroupEvent>,
) -> ApiResult<Json<GroupEvent>> {
    let pool = &state.pool;
    let (group_id, old_start) = editable(pool, client.user_id, event_id).await?;
    checked(&event)?;
    let title = event.title.trim();
    let game = event.game.as_ref();
    let (game_key, game_title, game_platform) = (
        game.map(|game| game.game_key.as_str()),
        game.map(|game| game.title.trim()),
        game.map(|game| game.platform.as_str()),
    );
    // A new time earns a new reminder.
    let is_moved = event.starts_at != old_start;
    sqlx::query!(
        "UPDATE group_events SET title = ?, game_key = ?, game_title = ?, game_platform = ?,
                starts_at = ?, duration_minutes = ?,
                reminded_at = CASE WHEN ? THEN NULL ELSE reminded_at END,
                started_at = CASE WHEN ? THEN NULL ELSE started_at END
         WHERE id = ?",
        title,
        game_key,
        game_title,
        game_platform,
        event.starts_at,
        event.duration_minutes,
        is_moved,
        is_moved,
        event_id
    )
    .execute(pool)
    .await?;
    group_changed(&state, group_id, Some(client.user_id), false).await?;
    Ok(Json(one_event(pool, client.user_id, event_id).await?))
}

async fn delete_event(
    State(state): State<AppState>,
    client: Client,
    Path(event_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let (group_id, _) = editable(&state.pool, client.user_id, event_id).await?;
    sqlx::query!("DELETE FROM group_events WHERE id = ?", event_id)
        .execute(&state.pool)
        .await?;
    group_changed(&state, group_id, Some(client.user_id), false).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn answer(
    State(state): State<AppState>,
    client: Client,
    Path(event_id): Path<i64>,
    Json(update): Json<RsvpUpdate>,
) -> ApiResult<Json<GroupEvent>> {
    let pool = &state.pool;
    let row = sqlx::query!(
        "SELECT group_id, starts_at, duration_minutes FROM group_events WHERE id = ?",
        event_id
    )
    .fetch_optional(pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    member_role(pool, row.group_id, client.user_id).await?;
    let now = now_seconds();
    if row.starts_at + row.duration_minutes * SECONDS_PER_MINUTE <= now {
        return Err(ApiError::Conflict("This event is over.".to_owned()));
    }
    match update.rsvp {
        Some(rsvp) => {
            let rsvp = rsvp.as_str();
            sqlx::query!(
                "INSERT INTO group_event_rsvps (event_id, user_id, rsvp, answered_at) VALUES (?, ?, ?, ?)
                 ON CONFLICT (event_id, user_id) DO UPDATE SET rsvp = excluded.rsvp, answered_at = excluded.answered_at",
                event_id,
                client.user_id,
                rsvp,
                now
            )
            .execute(pool)
            .await?;
        }
        None => {
            sqlx::query!(
                "DELETE FROM group_event_rsvps WHERE event_id = ? AND user_id = ?",
                event_id,
                client.user_id
            )
            .execute(pool)
            .await?;
        }
    }
    group_changed(&state, row.group_id, Some(client.user_id), false).await?;
    Ok(Json(one_event(pool, client.user_id, event_id).await?))
}

/// Sends reminders and start calls to members who answered going or maybe.
pub async fn send_reminders(state: AppState) {
    loop {
        tokio::time::sleep(SWEEP_INTERVAL).await;
        if let Err(error) = remind_once(&state, now_seconds()).await {
            tracing::warn!(?error, "could not send event reminders");
        }
    }
}

async fn remind_once(state: &AppState, now: i64) -> ApiResult<()> {
    let soon = now + EVENT_REMINDER_SECONDS;
    let reminders = sqlx::query_scalar!(
        "SELECT id FROM group_events WHERE reminded_at IS NULL AND starts_at > ? AND starts_at <= ?",
        now,
        soon
    )
    .fetch_all(&state.pool)
    .await?;
    for event_id in reminders {
        sqlx::query!(
            "UPDATE group_events SET reminded_at = ? WHERE id = ?",
            now,
            event_id
        )
        .execute(&state.pool)
        .await?;
        announce(state, event_id, false).await?;
    }
    let late = now - START_GRACE_SECONDS;
    let starts = sqlx::query_scalar!(
        "SELECT id FROM group_events WHERE started_at IS NULL AND starts_at <= ? AND starts_at > ?",
        now,
        late
    )
    .fetch_all(&state.pool)
    .await?;
    for event_id in starts {
        sqlx::query!(
            "UPDATE group_events SET started_at = ?, reminded_at = COALESCE(reminded_at, ?) WHERE id = ?",
            now,
            now,
            event_id
        )
        .execute(&state.pool)
        .await?;
        announce(state, event_id, true).await?;
    }
    Ok(())
}

async fn announce(state: &AppState, event_id: i64, is_starting: bool) -> ApiResult<()> {
    let people = sqlx::query_scalar!(
        "SELECT r.user_id FROM group_event_rsvps r
         JOIN group_events e ON e.id = r.event_id
         JOIN group_members m ON m.group_id = e.group_id AND m.user_id = r.user_id
         WHERE r.event_id = ? AND r.rsvp IN ('going', 'maybe')",
        event_id
    )
    .fetch_all(&state.pool)
    .await?;
    if !people.is_empty() {
        state.live.publish(
            Audience::Users(people),
            LiveEvent::EventReminder {
                event_id,
                is_starting,
            },
        );
    }
    Ok(())
}

#[cfg(test)]
pub(crate) async fn remind_at(state: &AppState, now: i64) -> ApiResult<()> {
    remind_once(state, now).await
}
