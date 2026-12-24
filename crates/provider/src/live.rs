//! Live events: one WebSocket per launcher at `GET /api/v1/events`. Each
//! event names its audience, and every connection checks it against its own
//! user before sending, so nobody hears about what they may not see.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use patina_core::events::{LiveEvent, PING_INTERVAL_SECONDS};
use sqlx::SqlitePool;
use tokio::sync::broadcast;

use crate::auth::Client;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Events waiting for slow connections. One that falls further behind is
/// told to resync.
const CHANNEL_CAPACITY: usize = 256;
const MAX_CONNECTIONS: usize = 512;
/// A launcher needs one; a few more cover reconnects that overlap.
const MAX_CONNECTIONS_PER_KEY: usize = 4;
/// Launchers send nothing but pongs and closes.
const MAX_INCOMING_BYTES: usize = 4 * 1024;
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
const RETRY_AFTER_FULL: Duration = Duration::from_secs(60);
/// How often new health alerts are looked for.
const ALERT_CHECK_INTERVAL: Duration = Duration::from_secs(60);

/// Who an event is for.
#[derive(Debug, Clone)]
pub enum Audience {
    Users(Vec<i64>),
    Everyone,
    /// People the owner chose to receive health alerts.
    AlertReceivers,
}

#[derive(Debug, Clone)]
pub struct Broadcast {
    audience: Audience,
    event: LiveEvent,
}

pub struct Hub {
    sender: broadcast::Sender<Broadcast>,
    total: AtomicUsize,
    per_key: Mutex<HashMap<i64, usize>>,
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            sender: broadcast::channel(CHANNEL_CAPACITY).0,
            total: AtomicUsize::new(0),
            per_key: Mutex::new(HashMap::new()),
        }
    }
}

/// Counts a connection until it drops.
pub struct Admission<'a> {
    hub: &'a Hub,
    key_id: i64,
}

impl Drop for Admission<'_> {
    fn drop(&mut self) {
        self.hub.total.fetch_sub(1, Ordering::SeqCst);
        if let Ok(mut per_key) = self.hub.per_key.lock()
            && let Some(count) = per_key.get_mut(&self.key_id)
        {
            *count = count.saturating_sub(1);
            if *count == 0 {
                per_key.remove(&self.key_id);
            }
        }
    }
}

impl Hub {
    /// Sends an event to every connection whose user is in the audience.
    /// Nobody connected is fine.
    pub fn publish(&self, audience: Audience, event: LiveEvent) {
        let _ = self.sender.send(Broadcast { audience, event });
    }

    fn admit(&self, key_id: i64) -> Option<Admission<'_>> {
        let mut per_key = self.per_key.lock().ok()?;
        let for_key = per_key.entry(key_id).or_insert(0);
        if *for_key >= MAX_CONNECTIONS_PER_KEY
            || self.total.load(Ordering::SeqCst) >= MAX_CONNECTIONS
        {
            return None;
        }
        *for_key += 1;
        self.total.fetch_add(1, Ordering::SeqCst);
        Some(Admission { hub: self, key_id })
    }

    #[cfg(test)]
    pub fn connection_count(&self) -> usize {
        self.total.load(Ordering::SeqCst)
    }
}

pub async fn events(
    State(state): State<AppState>,
    client: Client,
    upgrade: WebSocketUpgrade,
) -> ApiResult<Response> {
    // Checked before upgrading, so a refused launcher gets a JSON error.
    drop(
        state
            .live
            .admit(client.key_id)
            .ok_or(ApiError::RateLimited(RETRY_AFTER_FULL))?,
    );
    Ok(upgrade
        .max_message_size(MAX_INCOMING_BYTES)
        .max_frame_size(MAX_INCOMING_BYTES)
        .on_upgrade(move |socket| async move {
            let Some(admission) = state.live.admit(client.key_id) else {
                return;
            };
            serve(&state, &client, socket).await;
            drop(admission);
        }))
}

async fn serve(state: &AppState, client: &Client, mut socket: WebSocket) {
    let mut receiver = state.live.sender.subscribe();
    let mut ping = tokio::time::interval(Duration::from_secs(PING_INTERVAL_SECONDS));
    ping.tick().await;
    loop {
        tokio::select! {
            received = receiver.recv() => {
                let event = match received {
                    Ok(broadcast) => {
                        match is_for(&state.pool, client.user_id, &broadcast.audience).await {
                            Ok(true) => broadcast.event,
                            Ok(false) => continue,
                            Err(error) => {
                                tracing::warn!(%error, "could not check an event's audience");
                                continue;
                            }
                        }
                    }
                    // Fell behind: whatever was missed, a sync catches up.
                    Err(broadcast::error::RecvError::Lagged(_)) => LiveEvent::LibraryChanged,
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                if !send(&mut socket, &event).await {
                    break;
                }
            }
            _ = ping.tick() => {
                // A revoked key or a disabled person stops hearing at once.
                if !is_still_allowed(&state.pool, client.key_id).await {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
                let sent = tokio::time::timeout(SEND_TIMEOUT, socket.send(Message::Ping(Vec::new().into()))).await;
                if !matches!(sent, Ok(Ok(()))) {
                    break;
                }
            }
            // The launcher connects again once the Depot is back.
            () = state.run.stopped() => {
                let _ = tokio::time::timeout(SEND_TIMEOUT, socket.send(Message::Close(None))).await;
                break;
            }
            incoming = socket.recv() => match incoming {
                None | Some(Err(_) | Ok(Message::Close(_))) => break,
                Some(Ok(_)) => {}
            },
        }
    }
}

async fn send(socket: &mut WebSocket, event: &LiveEvent) -> bool {
    let Ok(text) = serde_json::to_string(event) else {
        return true;
    };
    matches!(
        tokio::time::timeout(SEND_TIMEOUT, socket.send(Message::Text(text.into()))).await,
        Ok(Ok(()))
    )
}

async fn is_for(pool: &SqlitePool, user_id: i64, audience: &Audience) -> Result<bool, sqlx::Error> {
    Ok(match audience {
        Audience::Everyone => true,
        Audience::Users(users) => users.contains(&user_id),
        Audience::AlertReceivers => sqlx::query_scalar!(
            r#"SELECT receives_alerts AS "receives_alerts: bool" FROM users WHERE id = ?"#,
            user_id
        )
        .fetch_optional(pool)
        .await?
        .unwrap_or(false),
    })
}

async fn is_still_allowed(pool: &SqlitePool, key_id: i64) -> bool {
    sqlx::query_scalar!(
        r#"SELECT 1 AS "allowed!: i64" FROM client_keys k JOIN users u ON u.id = k.user_id
           WHERE k.id = ? AND k.revoked_at IS NULL AND u.disabled_at IS NULL"#,
        key_id
    )
    .fetch_optional(pool)
    .await
    .is_ok_and(|row| row.is_some())
}

/// Tells a request's followers its new status.
pub async fn request_changed(state: &AppState, request_id: i64) {
    let result: Result<(), sqlx::Error> = async {
        let Some(request) = sqlx::query!(
            "SELECT title, status FROM requests WHERE id = ?",
            request_id
        )
        .fetch_optional(&state.pool)
        .await?
        else {
            return Ok(());
        };
        let followers = sqlx::query_scalar!(
            "SELECT user_id FROM request_followers WHERE request_id = ?",
            request_id
        )
        .fetch_all(&state.pool)
        .await?;
        let Some(status) = patina_core::requests::RequestStatus::from_text(&request.status) else {
            return Ok(());
        };
        state.live.publish(
            Audience::Users(followers),
            LiveEvent::RequestChanged {
                request_id,
                title: request.title,
                status,
            },
        );
        Ok(())
    }
    .await;
    if let Err(error) = result {
        tracing::warn!(%error, "could not announce a request change");
    }
}

/// Tells every launcher to sync: games, builds or access changed.
pub fn library_changed(state: &AppState) {
    // New and renamed games are described without waiting.
    state.metadata.wake();
    state
        .live
        .publish(Audience::Everyone, LiveEvent::LibraryChanged);
}

pub fn feed_changed(state: &AppState) {
    state
        .live
        .publish(Audience::Everyone, LiveEvent::FeedChanged);
}

/// Announces newly raised health alerts to the people chosen for them.
pub async fn watch_alerts(state: AppState) {
    let mut last_seen =
        match sqlx::query_scalar!(r#"SELECT COALESCE(MAX(id), 0) AS "id!: i64" FROM alerts"#)
            .fetch_one(&state.pool)
            .await
        {
            Ok(id) => id,
            Err(error) => {
                tracing::error!(%error, "alert announcements are off");
                return;
            }
        };
    let mut interval = tokio::time::interval(ALERT_CHECK_INTERVAL);
    loop {
        interval.tick().await;
        let raised = sqlx::query!(
            r#"SELECT id AS "id!", kind FROM alerts WHERE id > ? AND resolved_at IS NULL ORDER BY id"#,
            last_seen
        )
        .fetch_all(&state.pool)
        .await;
        let raised = match raised {
            Ok(raised) => raised,
            Err(error) => {
                tracing::warn!(%error, "could not look for new alerts");
                continue;
            }
        };
        for alert in raised {
            last_seen = last_seen.max(alert.id);
            if let Some(kind) = crate::health::parse_kind(&alert.kind) {
                state
                    .live
                    .publish(Audience::AlertReceivers, LiveEvent::Alert { kind });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;

    #[test]
    fn a_key_holds_a_bounded_number_of_connections() {
        let hub = Hub::default();
        let held: Vec<_> = (0..MAX_CONNECTIONS_PER_KEY)
            .map(|_| hub.admit(1).expect("under the cap"))
            .collect();
        assert!(hub.admit(1).is_none(), "one connection too many");
        assert!(hub.admit(2).is_some(), "other keys are not affected");
        drop(held);
        assert_eq!(hub.connection_count(), 0);
        assert!(hub.admit(1).is_some(), "freed when connections drop");
    }

    #[tokio::test]
    async fn events_reach_only_their_audience() {
        let pool = test_pool().await;
        sqlx::query(
            "INSERT INTO users (id, username, display_name, created_at, receives_alerts)
             VALUES (1, 'sam', 'Sam', 1, 0), (2, 'alex', 'Alex', 1, 1)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let followers = Audience::Users(vec![1]);
        assert!(is_for(&pool, 1, &followers).await.unwrap());
        assert!(!is_for(&pool, 2, &followers).await.unwrap());
        assert!(is_for(&pool, 2, &Audience::Everyone).await.unwrap());
        assert!(!is_for(&pool, 1, &Audience::AlertReceivers).await.unwrap());
        assert!(is_for(&pool, 2, &Audience::AlertReceivers).await.unwrap());
        assert!(!is_for(&pool, 3, &Audience::AlertReceivers).await.unwrap());
    }
}
