use laravel::db::{self, Transaction, query};
use laravel::model::create;
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use super::{ConsentState, ExportedCaptureEntry, consent_texts};
use crate::models::contact_consent::{ConsentPurpose, ContactConsent};
use crate::models::{ChannelCaptureEntry, Contact};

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

pub(super) async fn mirror_whatsapp_opt_in_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    channel: &str,
    actor_user_id: Option<i64>,
    now: Timestamp,
) -> laravel::Result<()> {
    let opted_out = is_whatsapp_opted_out(firm_id, contact_id).await?;
    if opted_out {
        return Ok(());
    }
    let latest = ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(ConsentPurpose::WhatsappMessaging.key()),
        )
        .order_by(ContactConsent::id.desc())
        .first()
        .await?;
    if latest.as_ref().is_some_and(|c| c.status == "active") {
        return Ok(());
    }
    let text = "Autorizo o recebimento de mensagens informativas por WhatsApp.";
    let texts = consent_texts();
    create!(ContactConsent {
        firm_id: firm_id,
        contact_id: contact_id,
        purpose: ConsentPurpose::WhatsappMessaging.key(),
        status: "active",
        authorized_address: None::<String>,
        text_version: texts.version.clone(),
        text_hash: hex::encode(Sha256::digest(text.as_bytes())),
        recorded_at: now,
        channel: channel.to_owned(),
        ip_address: None::<String>,
        user_agent: None::<String>,
        recorded_by_id: actor_user_id,
    })
    .await?;
    let _ = tx;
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

    let latest = ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(ConsentPurpose::WhatsappMessaging.key()),
        )
        .order_by(ContactConsent::id.desc())
        .first()
        .await?;

    if let Some(grant) = latest.filter(|c| c.status == "active") {
        create!(ContactConsent {
            firm_id: firm_id,
            contact_id: contact_id,
            purpose: ConsentPurpose::WhatsappMessaging.key(),
            status: "revoked",
            authorized_address: grant.authorized_address,
            text_version: grant.text_version,
            text_hash: grant.text_hash,
            recorded_at: now,
            channel: channel.to_owned(),
            recorded_by_id: actor_user_id,
            revoked_at: Some(now),
            grant_id: Some(grant.id),
            disposition: None::<String>,
        })
        .await?;
    }
    Ok(())
}

/// Returns true if the contact has opted out of WhatsApp messaging on any channel.
pub async fn is_whatsapp_opted_out(firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    let thread_opted_out = query!(
        "SELECT EXISTS (
            SELECT 1 FROM whatsapp_threads
            WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND opted_out_at IS NOT NULL
        )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    if thread_opted_out {
        return Ok(true);
    }

    let consent = ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(ConsentPurpose::WhatsappMessaging.key()),
        )
        .order_by(ContactConsent::id.desc())
        .first()
        .await?;

    Ok(consent.is_some_and(|c| c.status == "revoked"))
}

pub async fn load_consent_state(firm_id: i64, contact_id: i64) -> laravel::Result<ConsentState> {
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id))
        .first_or_fail()
        .await?;

    let sensitive =
        crate::services::contact_intake::current_consent(firm_id, contact_id, ConsentPurpose::ServiceSensitiveData)
            .await?
            .is_some_and(|c| c.status == "active");
    let newsletter = crate::services::contact_intake::current_consent(firm_id, contact_id, ConsentPurpose::Newsletter)
        .await?
        .is_some_and(|c| c.status == "active");

    let wa_consent =
        crate::services::contact_intake::current_consent(firm_id, contact_id, ConsentPurpose::WhatsappMessaging)
            .await?;
    let wa_thread_opted_out = query!(
        "SELECT EXISTS (
            SELECT 1 FROM whatsapp_threads
            WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND opted_out_at IS NOT NULL
        )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);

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
