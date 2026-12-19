use laravel::crypt::{self, Encrypted};
use laravel::db::{self, FromRow, Transaction};

use crate::models::{WhatsappConnection, WhatsappMessage};
use crate::services::whatsapp::webhook::{NormalizedWebhookMessage, normalize_whatsapp_phone, phone_hash_for_firm};

const BATCH_SIZE: i64 = 100;
const ERASED_HASH_PREFIX: &str = "erased:";

#[derive(FromRow)]
struct ThreadRotateRow {
    id: i64,
    firm_id: i64,
    phone_hash: String,
    phone_encrypted: Encrypted<String>,
    contact_name_encrypted: Option<Encrypted<String>>,
    ai_intake_state_encrypted: Option<Encrypted<String>>,
}

#[derive(FromRow)]
struct EventRotateRow {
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
/// `whatsapp_webhook_events` under the current `APP_KEY`. Run before serving traffic so erasure
/// (`scrub_for_contact`) never sees threads and events on mismatched hashes.
pub async fn recompute_phone_hashes() -> laravel::Result<(u64, u64)> {
    let threads = recompute_thread_hashes().await?;
    let events = recompute_event_hashes().await?;
    Ok((threads, events))
}

async fn ensure_no_thread_hash_collision(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    thread_id: i64,
    new_hash: &str,
) -> laravel::Result<()> {
    let conflict = tx
        .query("SELECT id FROM whatsapp_threads WHERE firm_id = $1 AND phone_hash = $2 AND id <> $3 LIMIT 1")
        .bind(firm_id)
        .bind(new_hash)
        .bind(thread_id)
        .select_one_as::<(i64,)>()
        .await?;
    if let Some((existing_id,)) = conflict {
        return Err(laravel::Error::msg(format!(
            "whatsapp_threads phone_hash collision in firm {firm_id}: thread {thread_id} conflicts with thread {existing_id}"
        )));
    }
    Ok(())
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
        let Some(new_hash) =
            desired_thread_phone_hash(row.firm_id, row.id, &row.phone_hash, row.phone_encrypted.as_str())?
        else {
            continue;
        };
        if row.phone_hash == new_hash {
            continue;
        }
        ensure_no_thread_hash_collision(tx, row.firm_id, row.id, &new_hash).await?;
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
        let Some(new_hash) = desired_event_phone_hash(
            row.firm_id,
            row.id,
            row.phone_hash.as_deref(),
            row.payload_encrypted.as_str(),
        )?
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
        let stale = ev.payload_encrypted.uses_previous_key();
        let new_hash = desired_event_phone_hash(
            ev.firm_id,
            ev.id,
            ev.phone_hash.as_deref(),
            ev.payload_encrypted.as_str(),
        )?;
        let hash_changed = new_hash.as_deref().is_some_and(|h| ev.phone_hash.as_deref() != Some(h));
        if !stale && !hash_changed {
            continue;
        }
        update_rotated_event(tx, &ev, stale, new_hash.as_deref()).await?;
        rotated += 1;
    }
    Ok((last_id, rotated))
}

async fn update_rotated_event(
    tx: &mut Transaction<'_>,
    ev: &EventRotateRow,
    stale: bool,
    new_hash: Option<&str>,
) -> laravel::Result<()> {
    let hash = new_hash.or(ev.phone_hash.as_deref());
    if stale {
        let payload = crypt::encrypt_string(ev.payload_encrypted.as_str())?;
        tx.query(
            "UPDATE whatsapp_webhook_events SET payload_encrypted = $1, phone_hash = $2 WHERE firm_id = $3 AND id = $4",
        )
        .bind(payload)
        .bind(hash)
        .bind(ev.firm_id)
        .bind(ev.id)
        .update()
        .await?;
        return Ok(());
    }
    tx.query("UPDATE whatsapp_webhook_events SET phone_hash = $1 WHERE firm_id = $2 AND id = $3")
        .bind(hash)
        .bind(ev.firm_id)
        .bind(ev.id)
        .update()
        .await?;
    Ok(())
}

fn thread_has_previous_key(t: &ThreadRotateRow) -> bool {
    t.phone_encrypted.uses_previous_key()
        || t.contact_name_encrypted
            .as_ref()
            .is_some_and(Encrypted::uses_previous_key)
        || t.ai_intake_state_encrypted
            .as_ref()
            .is_some_and(Encrypted::uses_previous_key)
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
        let stale = thread_has_previous_key(&t);
        let new_hash = desired_thread_phone_hash(t.firm_id, t.id, &t.phone_hash, t.phone_encrypted.as_str())?;
        let hash_changed = new_hash.as_deref().is_some_and(|h| t.phone_hash != h);
        if !stale && !hash_changed {
            continue;
        }
        if hash_changed {
            ensure_no_thread_hash_collision(tx, t.firm_id, t.id, new_hash.as_deref().unwrap_or(&t.phone_hash)).await?;
        }
        update_rotated_thread(tx, &t, stale, new_hash.as_deref()).await?;
        rotated += 1;
    }
    Ok((last_id, rotated))
}

fn reencrypt_thread_fields(t: &ThreadRotateRow) -> laravel::Result<(String, Option<String>, Option<String>)> {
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
    Ok((phone, name, state))
}

async fn update_rotated_thread(
    tx: &mut Transaction<'_>,
    t: &ThreadRotateRow,
    stale: bool,
    new_hash: Option<&str>,
) -> laravel::Result<()> {
    let hash = new_hash.unwrap_or(&t.phone_hash);
    if !stale {
        tx.query("UPDATE whatsapp_threads SET phone_hash = $1 WHERE firm_id = $2 AND id = $3")
            .bind(hash)
            .bind(t.firm_id)
            .bind(t.id)
            .update()
            .await?;
        return Ok(());
    }
    let (phone, name, state) = reencrypt_thread_fields(t)?;
    tx.query(
        "UPDATE whatsapp_threads
         SET phone_hash = $1, phone_encrypted = $2, contact_name_encrypted = $3, ai_intake_state_encrypted = $4
         WHERE firm_id = $5 AND id = $6",
    )
    .bind(hash)
    .bind(phone)
    .bind(name)
    .bind(state)
    .bind(t.firm_id)
    .bind(t.id)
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
