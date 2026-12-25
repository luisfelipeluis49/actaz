use laravel::crypt;
use laravel::db::{self, FromRow, Transaction};

use crate::services::whatsapp::webhook::{NormalizedWebhookMessage, normalize_whatsapp_phone, phone_hash_for_firm};
use crate::support::key_rotation::{Fault, open, rewrap, rotate_column_in_batches, skip_for};

const BATCH_SIZE: i64 = 100;
const ERASED_HASH_PREFIX: &str = "erased:";

#[derive(FromRow)]
struct ThreadRotateRow {
    id: i64,
    firm_id: i64,
    phone_hash: String,
    phone_encrypted: String,
    contact_name_encrypted: Option<String>,
    ai_intake_state_encrypted: Option<String>,
}

#[derive(FromRow)]
struct EventRotateRow {
    id: i64,
    firm_id: i64,
    phone_hash: Option<String>,
    payload_encrypted: String,
}

/// Re-wraps all encrypted WhatsApp fields and recomputes `phone_hash` blind indexes after `APP_KEY` rotation
/// (`sealed:rotate-keys`). `whatsapp_hourly_turn_caps` has no plaintext phone column and expires within 24h.
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    Ok(rotate_connections().await?
        + rotate_webhook_events().await?
        + rotate_threads().await?
        + rotate_messages().await?)
}

/// Idempotently recomputes keyed `phone_hash` values for non-erased `whatsapp_threads` and non-null
/// `whatsapp_webhook_events` under the current `APP_KEY`. Run before serving traffic so erasure
/// (`scrub_for_contact`) never sees threads and events on mismatched hashes.
pub async fn recompute_phone_hashes() -> laravel::Result<(u64, u64)> {
    let threads = recompute_thread_hashes().await?;
    let events = recompute_event_hashes().await?;
    Ok((threads, events))
}

/// Another thread of the firm that already has this hash. It exists when somebody wrote again while the older thread
/// still had the hash of the old key.
async fn thread_with_hash(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    thread_id: i64,
    new_hash: &str,
) -> laravel::Result<Option<i64>> {
    let other = tx
        .query("SELECT id FROM whatsapp_threads WHERE firm_id = $1 AND phone_hash = $2 AND id <> $3 LIMIT 1")
        .bind(firm_id)
        .bind(new_hash)
        .bind(thread_id)
        .select_one_as::<(i64,)>()
        .await?;
    Ok(other.map(|(id,)| id))
}

async fn recompute_thread_hashes() -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut updated = 0_u64;
    loop {
        let (last_id, count) = db::transaction(async |tx| recompute_thread_hash_batch(tx, after_id).await).await?;
        let Some(last_id) = last_id else {
            return Ok(updated);
        };
        after_id = last_id;
        updated += count;
    }
}

async fn recompute_thread_hash_batch(tx: &mut Transaction<'_>, after_id: i64) -> laravel::Result<(Option<i64>, u64)> {
    let rows = load_thread_batch(tx, after_id, true).await?;
    let mut last_id = None;
    let mut updated = 0_u64;
    for row in rows {
        last_id = Some(row.id);
        let Some(phone) = open("whatsapp_threads", row.id, Some(&row.phone_encrypted))? else {
            continue;
        };
        let Some(new_hash) = desired_thread_phone_hash(row.firm_id, row.id, &row.phone_hash, &phone.text)? else {
            continue;
        };
        if row.phone_hash == new_hash {
            continue;
        }
        if let Some(other) = thread_with_hash(tx, row.firm_id, row.id, &new_hash).await? {
            return Err(laravel::Error::msg(format!(
                "whatsapp_threads phone_hash collision in firm {}: thread {} conflicts with thread {other}",
                row.firm_id, row.id
            )));
        }
        tx.query("UPDATE whatsapp_threads SET phone_hash = $1 WHERE firm_id = $2 AND id = $3")
            .bind(new_hash)
            .bind(row.firm_id)
            .bind(row.id)
            .update()
            .await?;
        updated += 1;
    }
    Ok((last_id, updated))
}

async fn recompute_event_hashes() -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut updated = 0_u64;
    loop {
        let (last_id, count) = db::transaction(async |tx| recompute_event_hash_batch(tx, after_id).await).await?;
        let Some(last_id) = last_id else {
            return Ok(updated);
        };
        after_id = last_id;
        updated += count;
    }
}

async fn recompute_event_hash_batch(tx: &mut Transaction<'_>, after_id: i64) -> laravel::Result<(Option<i64>, u64)> {
    let rows = load_event_batch(tx, after_id, true).await?;
    let mut last_id = None;
    let mut updated = 0_u64;
    for row in rows {
        last_id = Some(row.id);
        let Some(payload) = open("whatsapp_webhook_events", row.id, Some(&row.payload_encrypted))? else {
            continue;
        };
        let Some(new_hash) = desired_event_phone_hash(row.firm_id, row.id, row.phone_hash.as_deref(), &payload.text)?
        else {
            continue;
        };
        if row.phone_hash.as_deref() == Some(new_hash.as_str()) {
            continue;
        }
        tx.query("UPDATE whatsapp_webhook_events SET phone_hash = $1 WHERE firm_id = $2 AND id = $3")
            .bind(new_hash)
            .bind(row.firm_id)
            .bind(row.id)
            .update()
            .await?;
        updated += 1;
    }
    Ok((last_id, updated))
}

async fn load_thread_batch(
    tx: &mut Transaction<'_>,
    after_id: i64,
    only_non_erased: bool,
) -> laravel::Result<Vec<ThreadRotateRow>> {
    let sql = if only_non_erased {
        "SELECT id, firm_id, phone_hash, phone_encrypted, contact_name_encrypted, ai_intake_state_encrypted
         FROM whatsapp_threads
         WHERE id > $1 AND phone_hash NOT LIKE 'erased:%'
         ORDER BY id LIMIT $2 FOR UPDATE"
    } else {
        "SELECT id, firm_id, phone_hash, phone_encrypted, contact_name_encrypted, ai_intake_state_encrypted
         FROM whatsapp_threads
         WHERE id > $1
         ORDER BY id LIMIT $2 FOR UPDATE"
    };
    tx.query(sql)
        .bind(after_id)
        .bind(BATCH_SIZE)
        .select_as::<ThreadRotateRow>()
        .await
}

async fn load_event_batch(
    tx: &mut Transaction<'_>,
    after_id: i64,
    only_non_null_hash: bool,
) -> laravel::Result<Vec<EventRotateRow>> {
    let sql = if only_non_null_hash {
        "SELECT id, firm_id, phone_hash, payload_encrypted
         FROM whatsapp_webhook_events
         WHERE id > $1 AND phone_hash IS NOT NULL
         ORDER BY id LIMIT $2 FOR UPDATE"
    } else {
        "SELECT id, firm_id, phone_hash, payload_encrypted
         FROM whatsapp_webhook_events
         WHERE id > $1
         ORDER BY id LIMIT $2 FOR UPDATE"
    };
    tx.query(sql)
        .bind(after_id)
        .bind(BATCH_SIZE)
        .select_as::<EventRotateRow>()
        .await
}

fn desired_thread_phone_hash(
    firm_id: i64,
    thread_id: i64,
    current_hash: &str,
    phone: &str,
) -> laravel::Result<Option<String>> {
    if current_hash.starts_with(ERASED_HASH_PREFIX) {
        return Ok(None);
    }
    let normalized = normalize_whatsapp_phone(phone);
    if normalized.is_empty() {
        tracing::warn!(
            firm_id,
            thread_id,
            "skipping whatsapp thread phone_hash recompute: empty normalized phone"
        );
        return Ok(None);
    }
    Ok(Some(phone_hash_for_firm(firm_id, &normalized)?))
}

fn desired_event_phone_hash(
    firm_id: i64,
    event_id: i64,
    current_hash: Option<&str>,
    payload: &str,
) -> laravel::Result<Option<String>> {
    if current_hash.is_none() {
        return Ok(None);
    }
    let Ok(parsed) = serde_json::from_str::<NormalizedWebhookMessage>(payload) else {
        tracing::warn!(
            firm_id,
            event_id,
            "skipping whatsapp event phone_hash recompute: unparseable payload"
        );
        return Ok(None);
    };
    let normalized = normalize_whatsapp_phone(&parsed.from);
    if normalized.is_empty() {
        tracing::warn!(
            firm_id,
            event_id,
            "skipping whatsapp event phone_hash recompute: empty normalized phone"
        );
        return Ok(None);
    }
    Ok(Some(phone_hash_for_firm(firm_id, &normalized)?))
}

async fn rotate_connections() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let connections = tx
            .query(
                "SELECT id, firm_id, access_token_encrypted, verify_token_encrypted
                 FROM whatsapp_connections ORDER BY id FOR UPDATE",
            )
            .select_as::<(i64, i64, String, String)>()
            .await?;
        let mut rotated = 0_u64;
        for (id, firm_id, access, verify) in connections {
            let access = rewrap("whatsapp_connections", id, Some(&access))?;
            let verify = rewrap("whatsapp_connections", id, Some(&verify))?;
            if access.is_none() && verify.is_none() {
                continue;
            }
            tx.query(
                "UPDATE whatsapp_connections
                 SET access_token_encrypted = COALESCE($1, access_token_encrypted),
                     verify_token_encrypted = COALESCE($2, verify_token_encrypted)
                 WHERE firm_id = $3 AND id = $4",
            )
            .bind(access)
            .bind(verify)
            .bind(firm_id)
            .bind(id)
            .update()
            .await?;
            rotated += 1;
        }
        Ok(rotated)
    })
    .await
}

async fn rotate_webhook_events() -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut rotated = 0_u64;
    loop {
        let (last_id, count) = db::transaction(async |tx| rotate_webhook_event_batch(tx, after_id).await).await?;
        let Some(last_id) = last_id else {
            return Ok(rotated);
        };
        after_id = last_id;
        rotated += count;
    }
}

async fn rotate_webhook_event_batch(tx: &mut Transaction<'_>, after_id: i64) -> laravel::Result<(Option<i64>, u64)> {
    let rows = load_event_batch(tx, after_id, false).await?;
    let mut last_id = None;
    let mut rotated = 0_u64;
    for ev in rows {
        last_id = Some(ev.id);
        let Some(payload) = open("whatsapp_webhook_events", ev.id, Some(&ev.payload_encrypted))? else {
            continue;
        };
        let new_hash = desired_event_phone_hash(ev.firm_id, ev.id, ev.phone_hash.as_deref(), &payload.text)?
            .filter(|hash| ev.phone_hash.as_deref() != Some(hash));
        if !payload.stale && new_hash.is_none() {
            continue;
        }
        let rewrapped = payload
            .stale
            .then(|| crypt::encrypt_string(&payload.text))
            .transpose()?;
        tx.query(
            "UPDATE whatsapp_webhook_events
             SET payload_encrypted = COALESCE($1, payload_encrypted), phone_hash = COALESCE($2, phone_hash)
             WHERE firm_id = $3 AND id = $4",
        )
        .bind(rewrapped)
        .bind(new_hash)
        .bind(ev.firm_id)
        .bind(ev.id)
        .update()
        .await?;
        rotated += 1;
    }
    Ok((last_id, rotated))
}

async fn rotate_threads() -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut rotated = 0_u64;
    loop {
        let (last_id, count) = db::transaction(async |tx| rotate_thread_batch(tx, after_id).await).await?;
        let Some(last_id) = last_id else {
            return Ok(rotated);
        };
        after_id = last_id;
        rotated += count;
    }
}

async fn rotate_thread_batch(tx: &mut Transaction<'_>, after_id: i64) -> laravel::Result<(Option<i64>, u64)> {
    let rows = load_thread_batch(tx, after_id, false).await?;
    let mut last_id = None;
    let mut rotated = 0_u64;
    for t in rows {
        last_id = Some(t.id);
        rotated += u64::from(rotate_thread(tx, &t).await?);
    }
    Ok((last_id, rotated))
}

/// Each field is written on its own, so an unreadable phone keeps its hash and does not hold back the other two. A hash
/// that another thread has already stays out too: the hash is unique, and the rest of the rotation goes on.
async fn rotate_thread(tx: &mut Transaction<'_>, t: &ThreadRotateRow) -> laravel::Result<bool> {
    let phone = open("whatsapp_threads", t.id, Some(&t.phone_encrypted))?;
    let mut new_hash = match &phone {
        Some(phone) => desired_thread_phone_hash(t.firm_id, t.id, &t.phone_hash, &phone.text)?,
        None => None,
    }
    .filter(|hash| *hash != t.phone_hash);
    if let Some(hash) = &new_hash
        && thread_with_hash(tx, t.firm_id, t.id, hash).await?.is_some()
    {
        skip_for(Fault::Duplicate, "whatsapp_threads", t.id)?;
        new_hash = None;
    }
    let phone = phone
        .filter(|phone| phone.stale)
        .map(|phone| crypt::encrypt_string(&phone.text))
        .transpose()?;
    let name = rewrap("whatsapp_threads", t.id, t.contact_name_encrypted.as_deref())?;
    let state = rewrap("whatsapp_threads", t.id, t.ai_intake_state_encrypted.as_deref())?;
    if new_hash.is_none() && phone.is_none() && name.is_none() && state.is_none() {
        return Ok(false);
    }
    tx.query(
        "UPDATE whatsapp_threads
         SET phone_hash = COALESCE($1, phone_hash),
             phone_encrypted = COALESCE($2, phone_encrypted),
             contact_name_encrypted = COALESCE($3, contact_name_encrypted),
             ai_intake_state_encrypted = COALESCE($4, ai_intake_state_encrypted)
         WHERE firm_id = $5 AND id = $6",
    )
    .bind(new_hash)
    .bind(phone)
    .bind(name)
    .bind(state)
    .bind(t.firm_id)
    .bind(t.id)
    .update()
    .await?;
    Ok(true)
}

async fn rotate_messages() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        rotate_column_in_batches(
            tx,
            "whatsapp_messages",
            "SELECT id, firm_id, body_encrypted FROM whatsapp_messages WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            "UPDATE whatsapp_messages SET body_encrypted = $1 WHERE firm_id = $2 AND id = $3",
        )
        .await
    })
    .await
}
