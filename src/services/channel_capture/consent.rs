use laravel::db::{self, FromRow, Transaction, query};
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use super::{ConsentState, ExportedCaptureEntry, consent_texts};
use crate::models::contact_consent::{ConsentPurpose, ContactConsent};
use crate::models::{ChannelCaptureEntry, Contact};

#[derive(FromRow)]
struct LatestConsentRow {
    id: i64,
    status: String,
    authorized_address: Option<String>,
    text_version: String,
    text_hash: String,
}

/// Mirrors an explicit WhatsApp opt-in into `contact_consents` unless already opted out.
pub async fn mirror_whatsapp_opt_in(
    firm_id: i64,
    contact_id: i64,
    channel: &str,
    actor_user_id: Option<i64>,
) -> laravel::Result<()> {
    let now = laravel::now();
    db::transaction(async |tx| {
        mirror_whatsapp_opt_in_tx(tx, firm_id, contact_id, channel, actor_user_id, now.timestamp()).await
    })
    .await
}

pub(crate) async fn mirror_whatsapp_opt_in_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    channel: &str,
    actor_user_id: Option<i64>,
    now: Timestamp,
) -> laravel::Result<()> {
    if is_whatsapp_opted_out_tx(tx, firm_id, contact_id).await? {
        return Ok(());
    }
    sync_threads_opted_in(tx, firm_id, contact_id, now).await?;
    let latest = latest_whatsapp_consent_tx(tx, firm_id, contact_id).await?;
    if latest.as_ref().is_some_and(|c| c.status == "active") {
        return Ok(());
    }
    insert_active_whatsapp_consent_tx(tx, firm_id, contact_id, channel, actor_user_id, now).await
}

/// Records a fresh active WhatsApp messaging consent after an explicit staff-recorded re-grant.
pub async fn record_whatsapp_opt_in_regrant(
    firm_id: i64,
    contact_id: i64,
    channel: &str,
    actor_user_id: Option<i64>,
    now: Timestamp,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        record_whatsapp_opt_in_regrant_tx(tx, firm_id, contact_id, channel, actor_user_id, now).await
    })
    .await
}

pub(crate) async fn record_whatsapp_opt_in_regrant_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    channel: &str,
    actor_user_id: Option<i64>,
    now: Timestamp,
) -> laravel::Result<()> {
    insert_active_whatsapp_consent_tx(tx, firm_id, contact_id, channel, actor_user_id, now).await
}

async fn insert_active_whatsapp_consent_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    channel: &str,
    actor_user_id: Option<i64>,
    now: Timestamp,
) -> laravel::Result<()> {
    let text = "Autorizo o recebimento de mensagens informativas por WhatsApp.";
    let texts = consent_texts();
    let hash = hex::encode(Sha256::digest(text.as_bytes()));
    tx.query(
        "INSERT INTO contact_consents
            (firm_id, contact_id, purpose, status, text_version, text_hash, recorded_at, channel, recorded_by_id)
         VALUES ($1, $2, $3, 'active', $4, $5, $6, $7, $8)",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(ConsentPurpose::WhatsappMessaging.key())
    .bind(texts.version.as_str())
    .bind(hash.as_str())
    .bind(now)
    .bind(channel)
    .bind(actor_user_id)
    .insert()
    .await?;
    Ok(())
}

async fn sync_threads_opted_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE whatsapp_threads
         SET opted_in_at = COALESCE(opted_in_at, $1), updated_at = $1
         WHERE firm_id = $2
           AND contact_id = $3
           AND (opted_out_at IS NULL OR (opted_in_at IS NOT NULL AND opted_in_at > opted_out_at))",
    )
    .bind(now)
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;
    Ok(())
}

/// Mirrors a WhatsApp opt-out (`SAIR`/`PARAR` or staff revocation) across `contact_consents` and `whatsapp_threads`.
pub async fn mirror_whatsapp_opt_out(
    firm_id: i64,
    contact_id: i64,
    channel: &str,
    actor_user_id: Option<i64>,
) -> laravel::Result<()> {
    let now = laravel::now();
    db::transaction(async |tx| {
        mirror_whatsapp_opt_out_tx(tx, firm_id, contact_id, channel, actor_user_id, now.timestamp()).await
    })
    .await
}

pub(crate) async fn mirror_whatsapp_opt_out_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    channel: &str,
    actor_user_id: Option<i64>,
    now: Timestamp,
) -> laravel::Result<()> {
    mark_threads_opted_out(tx, firm_id, contact_id, now).await?;
    let latest = latest_whatsapp_consent_tx(tx, firm_id, contact_id).await?;
    if let Some(grant) = latest.filter(|c| c.status == "active") {
        insert_revoked_whatsapp_consent_tx(tx, firm_id, contact_id, channel, actor_user_id, now, &grant).await?;
    }
    Ok(())
}

async fn insert_revoked_whatsapp_consent_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    channel: &str,
    actor_user_id: Option<i64>,
    now: Timestamp,
    grant: &LatestConsentRow,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO contact_consents
            (firm_id, contact_id, purpose, status, authorized_address, text_version, text_hash,
             recorded_at, channel, recorded_by_id, revoked_at, grant_id)
         VALUES ($1, $2, $3, 'revoked', $4, $5, $6, $7, $8, $9, $7, $10)",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(ConsentPurpose::WhatsappMessaging.key())
    .bind(grant.authorized_address.as_deref())
    .bind(grant.text_version.as_str())
    .bind(grant.text_hash.as_str())
    .bind(now)
    .bind(channel)
    .bind(actor_user_id)
    .bind(grant.id)
    .insert()
    .await?;
    Ok(())
}

async fn mark_threads_opted_out(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE whatsapp_threads
         SET opted_out_at = COALESCE(opted_out_at, $1), updated_at = $1
         WHERE firm_id = $2 AND contact_id = $3",
    )
    .bind(now)
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;
    Ok(())
}

/// Returns true if the contact has opted out of WhatsApp messaging on any channel (inside a transaction).
pub(crate) async fn is_whatsapp_opted_out_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<bool> {
    if whatsapp_thread_opted_out_tx(tx, firm_id, contact_id).await? {
        return Ok(true);
    }
    let consent = latest_whatsapp_consent_tx(tx, firm_id, contact_id).await?;
    Ok(consent.is_some_and(|c| c.status == "revoked"))
}

async fn latest_whatsapp_consent_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<Option<LatestConsentRow>> {
    tx.query(
        "SELECT id, status, authorized_address, text_version, text_hash
         FROM contact_consents
         WHERE firm_id = $1 AND contact_id = $2 AND purpose = $3
         ORDER BY id DESC
         LIMIT 1",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(ConsentPurpose::WhatsappMessaging.key())
    .select_one_as::<LatestConsentRow>()
    .await
}

async fn whatsapp_thread_opted_out_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<bool> {
    let opted_out = tx
        .query(
            "SELECT EXISTS (
                SELECT 1 FROM whatsapp_threads
                WHERE firm_id = $1
                  AND contact_id = $2
                  AND opted_out_at IS NOT NULL
                  AND (opted_in_at IS NULL OR opted_out_at >= opted_in_at)
            )",
        )
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<bool>()
        .await?;
    Ok(opted_out.unwrap_or(false))
}

/// Returns true if the contact has opted out of WhatsApp messaging on any channel.
pub async fn is_whatsapp_opted_out(firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    if whatsapp_thread_opted_out(firm_id, contact_id).await? {
        return Ok(true);
    }
    let consent = latest_whatsapp_consent(firm_id, contact_id).await?;
    Ok(consent.is_some_and(|c| c.status == "revoked"))
}

async fn latest_whatsapp_consent(firm_id: i64, contact_id: i64) -> laravel::Result<Option<ContactConsent>> {
    ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(ConsentPurpose::WhatsappMessaging.key()),
        )
        .order_by(ContactConsent::id.desc())
        .first()
        .await
}

async fn whatsapp_thread_opted_out(firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    let opted_out = query!(
        "SELECT EXISTS (
            SELECT 1 FROM whatsapp_threads
            WHERE firm_id = {firm_id}
              AND contact_id = {contact_id}
              AND opted_out_at IS NOT NULL
              AND (opted_in_at IS NULL OR opted_out_at >= opted_in_at)
        )"
    )
    .scalar::<bool>()
    .await?;
    Ok(opted_out.unwrap_or(false))
}

pub async fn load_consent_state(firm_id: i64, contact_id: i64) -> laravel::Result<ConsentState> {
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id))
        .first_or_fail()
        .await?;
    let sensitive = has_active_consent(firm_id, contact_id, ConsentPurpose::ServiceSensitiveData).await?;
    let newsletter = has_active_consent(firm_id, contact_id, ConsentPurpose::Newsletter).await?;
    let wa_consent =
        crate::services::contact_intake::current_consent(firm_id, contact_id, ConsentPurpose::WhatsappMessaging)
            .await?;
    let wa_thread_opted_out = whatsapp_thread_opted_out(firm_id, contact_id).await?;

    let whatsapp_messaging = if wa_thread_opted_out || wa_consent.as_ref().is_some_and(|c| c.status == "revoked") {
        Some(false)
    } else if wa_consent.as_ref().is_some_and(|c| c.status == "active") {
        Some(true)
    } else {
        None
    };

    Ok(ConsentState {
        privacy_acknowledged: contact.privacy_acknowledged_at.is_some(),
        service_sensitive_data: sensitive,
        newsletter,
        whatsapp_messaging,
    })
}

async fn has_active_consent(firm_id: i64, contact_id: i64, purpose: ConsentPurpose) -> laravel::Result<bool> {
    let current = crate::services::contact_intake::current_consent(firm_id, contact_id, purpose).await?;
    Ok(current.is_some_and(|c| c.status == "active"))
}

/// LGPD data-subject portability export for a contact's channel capture entries.
pub async fn export_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedCaptureEntry>> {
    let entries = ChannelCaptureEntry::query()
        .filter(ChannelCaptureEntry::firm_id.eq(firm_id) & ChannelCaptureEntry::contact_id.eq(contact_id))
        .order_by(ChannelCaptureEntry::captured_at.asc())
        .order_by(ChannelCaptureEntry::id.asc())
        .get()
        .await?;

    Ok(entries
        .into_iter()
        .map(|e| ExportedCaptureEntry {
            id: e.id,
            channel: e.channel,
            entry_point: e.entry_point,
            status: e.status,
            potential_duplicate: e.potential_duplicate,
            needs_human_reply: e.needs_human_reply,
            matched_by: e.matched_by,
            captured_at: e.captured_at.as_second(),
        })
        .collect())
}

/// Scrubs or deletes capture entries during CRM contact erasure or anonymization (ADR 0030).
pub async fn scrub_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    query!("DELETE FROM channel_capture_entries WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;
    Ok(())
}

/// Transaction-scoped variant of [`scrub_for_contact`].
pub async fn scrub_for_contact_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query("DELETE FROM channel_capture_entries WHERE firm_id = $1 AND contact_id = $2")
        .bind(firm_id)
        .bind(contact_id)
        .delete()
        .await?;
    Ok(())
}
