use laravel::crypt::{self, Encrypted};
use laravel::db;

use crate::models::{WhatsappConnection, WhatsappMessage, WhatsappThread, WhatsappWebhookEvent};

/// Re-wraps all encrypted WhatsApp fields after `APP_KEY` rotation (`sealed:rotate-keys`).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    Ok(rotate_connections().await?
        + rotate_webhook_events().await?
        + rotate_threads().await?
        + rotate_messages().await?)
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
             WHERE id = {c.id}"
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
        if !ev.payload_encrypted.uses_previous_key() {
            continue;
        }
        let payload = crypt::encrypt_string(ev.payload_encrypted.as_str())?;
        db::query!("UPDATE whatsapp_webhook_events SET payload_encrypted = {payload} WHERE id = {ev.id}")
            .update()
            .await?;
        rotated += 1;
    }
    Ok(rotated)
}

async fn rotate_threads() -> laravel::Result<u64> {
    let mut rotated = 0_u64;
    for t in WhatsappThread::query().get().await? {
        let stale = t.phone_encrypted.uses_previous_key()
            || t.contact_name_encrypted
                .as_ref()
                .is_some_and(Encrypted::uses_previous_key)
            || t.ai_intake_state_encrypted
                .as_ref()
                .is_some_and(Encrypted::uses_previous_key);
        if !stale {
            continue;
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
             SET phone_encrypted = {phone}, contact_name_encrypted = {name}, ai_intake_state_encrypted = {state}
             WHERE id = {t.id}"
        )
        .update()
        .await?;
        rotated += 1;
    }
    Ok(rotated)
}

async fn rotate_messages() -> laravel::Result<u64> {
    let mut rotated = 0_u64;
    for m in WhatsappMessage::query().get().await? {
        if !m.body_encrypted.uses_previous_key() {
            continue;
        }
        let body = crypt::encrypt_string(m.body_encrypted.as_str())?;
        db::query!("UPDATE whatsapp_messages SET body_encrypted = {body} WHERE id = {m.id}")
            .update()
            .await?;
        rotated += 1;
    }
    Ok(rotated)
}
