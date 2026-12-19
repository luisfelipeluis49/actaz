use laravel::crypt::{self, Encrypted};
use laravel::db::{self, FromRow, Transaction};

use crate::models::{WhatsappConnection, WhatsappMessage, WhatsappThread, WhatsappWebhookEvent};
use crate::services::whatsapp::webhook::{NormalizedWebhookMessage, normalize_whatsapp_phone, phone_hash_for_firm};

const BATCH_SIZE: i64 = 100;
const ERASED_HASH_PREFIX: &str = "erased:";

#[derive(FromRow)]
struct ThreadHashRow {
    id: i64,
    firm_id: i64,
    phone_hash: String,
    phone_encrypted: Encrypted<String>,
}

#[derive(FromRow)]
struct EventHashRow {
    id: i64,
    firm_id: i64,
    phone_hash: Option<String>,
    payload_encrypted: Encrypted<String>,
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
/// `whatsapp_webhook_events` under the current `APP_KEY`. Returns `(threads_updated, events_updated)`.
pub async fn recompute_phone_hashes() -> laravel::Result<(u64, u64)> {
    let threads = recompute_thread_hashes().await?;
    let events = recompute_event_hashes().await?;
    Ok((threads, events))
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
    let rows = tx
        .query(
            "SELECT id, firm_id, phone_hash, phone_encrypted
             FROM whatsapp_threads
             WHERE id > $1 AND phone_hash NOT LIKE 'erased:%'
             ORDER BY id
             LIMIT $2
             FOR UPDATE",
        )
        .bind(after_id)
        .bind(BATCH_SIZE)
        .select_as::<ThreadHashRow>()
        .await?;
    let mut last_id = None;
    let mut updated = 0_u64;
    for row in rows {
        last_id = Some(row.id);
        let Some(new_hash) = desired_thread_phone_hash(row.firm_id, &row.phone_hash, row.phone_encrypted.as_str())?
        else {
            continue;
        };
        if row.phone_hash == new_hash {
            continue;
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
    let rows = tx
        .query(
            "SELECT id, firm_id, phone_hash, payload_encrypted
             FROM whatsapp_webhook_events
             WHERE id > $1 AND phone_hash IS NOT NULL
             ORDER BY id
             LIMIT $2
             FOR UPDATE",
        )
        .bind(after_id)
        .bind(BATCH_SIZE)
        .select_as::<EventHashRow>()
        .await?;
    let mut last_id = None;
    let mut updated = 0_u64;
    for row in rows {
        last_id = Some(row.id);
        let Some(new_hash) =
            desired_event_phone_hash(row.firm_id, row.phone_hash.as_deref(), row.payload_encrypted.as_str())?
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

fn desired_thread_phone_hash(firm_id: i64, current_hash: &str, phone: &str) -> laravel::Result<Option<String>> {
    if current_hash.starts_with(ERASED_HASH_PREFIX) {
        return Ok(None);
    }
    let normalized = normalize_whatsapp_phone(phone);
    Ok(Some(phone_hash_for_firm(firm_id, &normalized)?))
}

fn desired_event_phone_hash(
    firm_id: i64,
    current_hash: Option<&str>,
    payload: &str,
) -> laravel::Result<Option<String>> {
    if current_hash.is_none() {
        return Ok(None);
    }
    let Ok(parsed) = serde_json::from_str::<NormalizedWebhookMessage>(payload) else {
        return Ok(None);
    };
    let normalized = normalize_whatsapp_phone(&parsed.from);
    Ok(Some(phone_hash_for_firm(firm_id, &normalized)?))
}

async fn rotate_connections() -> laravel::Result<u64> {
    let mut rotated = 0_u64;
    for c in WhatsappConnection::query().get().await? {
        if !c.access_token_encrypted.uses_previous_key() && !c.verify_token_encrypted.uses_previous_key() {
            continue;
        }
        let access = crypt::encrypt_string(c.access_token_encrypted.as_str())?;
        let verify = crypt::encrypt_string(c.verify_token_encrypted.as_str())?;
        db::query!(
            "UPDATE whatsapp_connections
             SET access_token_encrypted = {access}, verify_token_encrypted = {verify}
             WHERE firm_id = {c.firm_id} AND id = {c.id}"
        )
        .update()
        .await?;
        rotated += 1;
    }
    Ok(rotated)
}

async fn rotate_webhook_events() -> laravel::Result<u64> {
    let mut rotated = 0_u64;
    for ev in WhatsappWebhookEvent::query().get().await? {
        let stale = ev.payload_encrypted.uses_previous_key();
        let new_hash = desired_event_phone_hash(ev.firm_id, ev.phone_hash.as_deref(), ev.payload_encrypted.as_str())?;
        let hash_changed = new_hash.as_deref().is_some_and(|h| ev.phone_hash.as_deref() != Some(h));
        if !stale && !hash_changed {
            continue;
        }
        update_rotated_event(&ev, stale, new_hash.as_deref()).await?;
        rotated += 1;
    }
    Ok(rotated)
}

async fn update_rotated_event(ev: &WhatsappWebhookEvent, stale: bool, new_hash: Option<&str>) -> laravel::Result<()> {
    let hash = new_hash.or(ev.phone_hash.as_deref());
    if stale {
        let payload = crypt::encrypt_string(ev.payload_encrypted.as_str())?;
        db::query!(
            "UPDATE whatsapp_webhook_events
             SET payload_encrypted = {payload}, phone_hash = {hash}
             WHERE firm_id = {ev.firm_id} AND id = {ev.id}"
        )
        .update()
        .await?;
    } else {
        db::query!(
            "UPDATE whatsapp_webhook_events
             SET phone_hash = {hash}
             WHERE firm_id = {ev.firm_id} AND id = {ev.id}"
        )
        .update()
        .await?;
    }
    Ok(())
}

fn thread_has_previous_key(t: &WhatsappThread) -> bool {
    t.phone_encrypted.uses_previous_key()
        || t.contact_name_encrypted
            .as_ref()
            .is_some_and(Encrypted::uses_previous_key)
        || t.ai_intake_state_encrypted
            .as_ref()
            .is_some_and(Encrypted::uses_previous_key)
}

async fn rotate_threads() -> laravel::Result<u64> {
    let mut rotated = 0_u64;
    for t in WhatsappThread::query().get().await? {
        let stale = thread_has_previous_key(&t);
        let new_hash = desired_thread_phone_hash(t.firm_id, &t.phone_hash, t.phone_encrypted.as_str())?;
        let hash_changed = new_hash.as_deref().is_some_and(|h| t.phone_hash != h);
        if !stale && !hash_changed {
            continue;
        }
        update_rotated_thread(&t, stale, new_hash.as_deref()).await?;
        rotated += 1;
    }
    Ok(rotated)
}

async fn update_rotated_thread(t: &WhatsappThread, stale: bool, new_hash: Option<&str>) -> laravel::Result<()> {
    let hash = new_hash.unwrap_or(&t.phone_hash);
    if !stale {
        db::query!("UPDATE whatsapp_threads SET phone_hash = {hash} WHERE firm_id = {t.firm_id} AND id = {t.id}")
            .update()
            .await?;
        return Ok(());
    }
    let phone = crypt::encrypt_string(t.phone_encrypted.as_str())?;
    let name = t
        .contact_name_encrypted
        .as_deref()
        .map(|v| crypt::encrypt_string(v))
        .transpose()?;
    let state = t
        .ai_intake_state_encrypted
        .as_deref()
        .map(|v| crypt::encrypt_string(v))
        .transpose()?;
    db::query!(
        "UPDATE whatsapp_threads
         SET phone_hash = {hash}, phone_encrypted = {phone},
             contact_name_encrypted = {name}, ai_intake_state_encrypted = {state}
         WHERE firm_id = {t.firm_id} AND id = {t.id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn rotate_messages() -> laravel::Result<u64> {
    let mut rotated = 0_u64;
    for m in WhatsappMessage::query().get().await? {
        if !m.body_encrypted.uses_previous_key() {
            continue;
        }
        let body = crypt::encrypt_string(m.body_encrypted.as_str())?;
        db::query!("UPDATE whatsapp_messages SET body_encrypted = {body} WHERE firm_id = {m.firm_id} AND id = {m.id}")
            .update()
            .await?;
        rotated += 1;
    }
    Ok(rotated)
}
