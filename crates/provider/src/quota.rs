//! Download allowances per client key. A file that starts is served whole;
//! the next request after the allowance is used up is refused until older
//! downloads leave the rolling window.

use patina_core::api::{KeyQuota, QuotaPeriod, QuotaUsage};
use sqlx::SqlitePool;

use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};

/// Usage is shown over 30 days for a key without an allowance.
const UNLIMITED_WINDOW_SECONDS: i64 = QuotaPeriod::Month.window_seconds();

pub fn from_columns(bytes: Option<i64>, period: Option<&str>) -> Option<KeyQuota> {
    Some(KeyQuota {
        bytes: bytes?,
        period: QuotaPeriod::parse(period?)?,
    })
}

/// Bytes the key downloaded in the last `window_seconds`.
pub async fn used_bytes(pool: &SqlitePool, key_id: i64, window_seconds: i64) -> ApiResult<i64> {
    let since = now_seconds() - window_seconds;
    Ok(sqlx::query_scalar!(
        r#"SELECT COALESCE(SUM(bytes), 0) AS "bytes!: i64" FROM downloads
           WHERE key_id = ? AND requested_at > ?"#,
        key_id,
        since
    )
    .fetch_one(pool)
    .await?)
}

async fn allowance(pool: &SqlitePool, key_id: i64) -> ApiResult<Option<KeyQuota>> {
    let row = sqlx::query!(
        "SELECT quota_bytes, quota_period FROM client_keys WHERE id = ?",
        key_id
    )
    .fetch_optional(pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    Ok(from_columns(row.quota_bytes, row.quota_period.as_deref()))
}

/// The key's allowance and what it used: the allowance's window, else 30 days.
pub async fn usage(pool: &SqlitePool, key_id: i64) -> ApiResult<(Option<KeyQuota>, i64)> {
    let quota = allowance(pool, key_id).await?;
    let window = quota.map_or(UNLIMITED_WINDOW_SECONDS, |quota| {
        quota.period.window_seconds()
    });
    Ok((quota, used_bytes(pool, key_id, window).await?))
}

pub async fn quota_usage(pool: &SqlitePool, key_id: i64) -> ApiResult<Option<QuotaUsage>> {
    let (quota, used_bytes) = usage(pool, key_id).await?;
    Ok(quota.map(|quota| QuotaUsage { quota, used_bytes }))
}

/// Refuses a new file request once the allowance is used up.
/// Runs for every file: a key without an allowance costs no sum.
pub async fn check(pool: &SqlitePool, key_id: i64) -> ApiResult<()> {
    let Some(quota) = allowance(pool, key_id).await? else {
        return Ok(());
    };
    if used_bytes(pool, key_id, quota.period.window_seconds()).await? >= quota.bytes {
        return Err(ApiError::QuotaReached);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_stored_columns() {
        assert_eq!(
            from_columns(Some(5), Some("day")),
            Some(KeyQuota {
                bytes: 5,
                period: QuotaPeriod::Day
            })
        );
        assert_eq!(from_columns(None, Some("day")), None);
        assert_eq!(from_columns(Some(5), Some("week")), None);
    }
}
