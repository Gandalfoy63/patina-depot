//! Performance reports: session summaries people share. Everyone on the
//! Depot reads them, grouped by hardware and settings; each person keeps
//! their latest few per game.

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use patina_core::emulator_data::HardwarePreset;
use patina_core::performance::{
    GamePerformance, NewPerformanceReport, PerformanceGroup, is_valid_report, median,
};
use patina_core::saves::is_valid_game_key;
use serde::Deserialize;

use super::social::invalid;
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::ApiResult;
use crate::state::AppState;

/// Reports read per game; older ones still count for their author's limit.
const MAX_REPORTS_READ: i64 = 1000;
/// Reports one person keeps per game: the oldest goes first.
const REPORTS_KEPT_PER_GAME: i64 = 10;

pub fn router() -> Router<AppState> {
    Router::new().route(
        "/social/performance",
        get(reports).post(share_report).delete(delete_reports),
    )
}

#[derive(Deserialize)]
struct GameQuery {
    game_key: String,
}

type GroupKey = (
    HardwarePreset,
    String,
    Option<String>,
    Option<HardwarePreset>,
);

#[derive(Default)]
struct Collected {
    average: Vec<f32>,
    low: Vec<f32>,
    updated_at: i64,
}

async fn reports(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<GameQuery>,
) -> ApiResult<Json<GamePerformance>> {
    if !is_valid_game_key(&query.game_key) {
        return Err(invalid("The game key is not valid."));
    }
    let rows = sqlx::query!(
        r#"SELECT r.user_id, r.device, r.gpu, r.emulator_id, r.settings_preset,
                  r.average_fps, r.low_fps, r.created_at
           FROM performance_reports r JOIN users u ON u.id = r.user_id
           WHERE r.game_key = ? AND u.disabled_at IS NULL
           ORDER BY r.created_at DESC LIMIT ?"#,
        query.game_key,
        MAX_REPORTS_READ
    )
    .fetch_all(&state.pool)
    .await?;
    let mut my_report_count: u32 = 0;
    let mut groups: HashMap<GroupKey, Collected> = HashMap::new();
    for row in rows {
        if row.user_id == client.user_id {
            my_report_count += 1;
        }
        // Rows are written through `HardwarePreset`; an unknown one is skipped.
        let Some(device) = HardwarePreset::parse(&row.device) else {
            continue;
        };
        let settings_preset = match row.settings_preset.as_deref() {
            Some(text) => match HardwarePreset::parse(text) {
                Some(preset) => Some(preset),
                None => continue,
            },
            None => None,
        };
        let collected = groups
            .entry((device, row.gpu, row.emulator_id, settings_preset))
            .or_default();
        collected.average.push(row.average_fps as f32);
        collected.low.push(row.low_fps as f32);
        collected.updated_at = collected.updated_at.max(row.created_at);
    }
    let mut groups: Vec<PerformanceGroup> = groups
        .into_iter()
        .filter_map(
            |((device, gpu, emulator_id, settings_preset), mut collected)| {
                Some(PerformanceGroup {
                    device,
                    gpu,
                    emulator_id,
                    settings_preset,
                    report_count: u32::try_from(collected.average.len()).unwrap_or(u32::MAX),
                    average_fps: median(&mut collected.average)?,
                    low_fps: median(&mut collected.low)?,
                    updated_at: collected.updated_at,
                })
            },
        )
        .collect();
    groups.sort_by(|left, right| {
        right
            .report_count
            .cmp(&left.report_count)
            .then(right.updated_at.cmp(&left.updated_at))
    });
    Ok(Json(GamePerformance {
        groups,
        my_report_count,
    }))
}

async fn share_report(
    State(state): State<AppState>,
    client: Client,
    Json(report): Json<NewPerformanceReport>,
) -> ApiResult<StatusCode> {
    if !is_valid_report(&report) {
        return Err(invalid("The report is not valid."));
    }
    let device = report.device.as_str();
    let settings_preset = report.settings_preset.map(HardwarePreset::as_str);
    let cpu = report.cpu.trim();
    let gpu = report.gpu.trim();
    let average_fps = f64::from(report.average_fps);
    let low_fps = f64::from(report.low_fps);
    let now = now_seconds();
    let mut transaction = state.pool.begin().await?;
    sqlx::query!(
        "INSERT INTO performance_reports (user_id, game_key, device, cpu, gpu, emulator_id,
             settings_preset, average_fps, low_fps, stutter_count, duration_seconds, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        client.user_id,
        report.game_key,
        device,
        cpu,
        gpu,
        report.emulator_id,
        settings_preset,
        average_fps,
        low_fps,
        report.stutter_count,
        report.duration_seconds,
        now
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query!(
        "DELETE FROM performance_reports WHERE user_id = ?1 AND game_key = ?2 AND id NOT IN (
             SELECT id FROM performance_reports WHERE user_id = ?1 AND game_key = ?2
             ORDER BY created_at DESC, id DESC LIMIT ?3)",
        client.user_id,
        report.game_key,
        REPORTS_KEPT_PER_GAME
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_reports(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<GameQuery>,
) -> ApiResult<StatusCode> {
    if !is_valid_game_key(&query.game_key) {
        return Err(invalid("The game key is not valid."));
    }
    sqlx::query!(
        "DELETE FROM performance_reports WHERE user_id = ? AND game_key = ?",
        client.user_id,
        query.game_key
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
