use laravel::db::Transaction;
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use super::CaptureSender;

pub(super) fn cap_source_key(firm_id: i64, sender: &CaptureSender) -> String {
    if let Some(ip) = sender.ip_address.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let mut hasher = Sha256::new();
        hasher.update(firm_id.to_string().as_bytes());
        hasher.update(b":ip:");
        hasher.update(ip.as_bytes());
        return format!("ip:{}", hex::encode(hasher.finalize()));
    }
    if let Some(phone) = sender.phone.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let mut hasher = Sha256::new();
        hasher.update(firm_id.to_string().as_bytes());
        hasher.update(b":phone:");
        hasher.update(phone.as_bytes());
        return format!("sender:{}", hex::encode(hasher.finalize()));
    }
    "anon".to_owned()
}

/// Atomically claims one slot in the per-firm, per-channel, per-source hourly cap.
/// Returns `Ok(false)` when `cap <= 0` or the cap has been reached.
pub(super) async fn claim_hourly_cap(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    channel: &str,
    source_key: &str,
    now: Timestamp,
    cap: i32,
) -> laravel::Result<bool> {
    if cap <= 0 {
        return Ok(false);
    }
    let hour_secs = (now.as_second() / 3600) * 3600;
    let window_hour = Timestamp::from_second(hour_secs).unwrap_or(now);
    let claimed = tx
        .query(
            "INSERT INTO channel_capture_hourly_caps (firm_id, channel, source_key, window_hour, created_count)
             SELECT $1, $2::text, $3::text, $4, 1
             WHERE $5 > 0
             ON CONFLICT (firm_id, channel, source_key, window_hour)
             DO UPDATE SET created_count = channel_capture_hourly_caps.created_count + 1
             WHERE channel_capture_hourly_caps.created_count < $5
             RETURNING created_count",
        )
        .bind(firm_id)
        .bind(channel)
        .bind(source_key)
        .bind(window_hour)
        .bind(cap)
        .scalar::<i32>()
        .await?;

    Ok(claimed.is_some())
}
