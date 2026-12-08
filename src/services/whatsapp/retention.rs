use std::sync::Arc;

use laravel::crypt::{self, Encrypted};
use laravel::db;
use laravel::model::{create, update};
use serde::Serialize;

use crate::models::{WhatsappConnection, WhatsappMessage, WhatsappThread, WhatsappWebhookEvent, record_activity};

use super::WhatsappClient;

#[derive(Clone, Debug, Serialize)]
pub struct ExportedWhatsappMessage {
    pub direction: String,
    pub message_type: String,
    pub sender_kind: String,
    pub body: String,
    pub template_name: Option<String>,
    pub event_timestamp: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedWhatsappThread {
    pub thread_id: i64,
    pub phone: String,
    pub opted_in_at: Option<i64>,
    pub opted_out_at: Option<i64>,
    pub messages: Vec<ExportedWhatsappMessage>,
}

async fn ensure_connection_active(firm_id: i64) -> laravel::Result<()> {
    if let Some(conn) = WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(firm_id))
        .first()
        .await?
        && (conn.status != "connected" || conn.access_token_encrypted.as_str().is_empty())
    {
        return Err(laravel::abort_with(422, "A conexão do WhatsApp está desconectada."));
    }
    Ok(())
}

/// Sends a manual staff reply inside the 24-hour customer service window.
pub async fn send_manual_reply(
    firm_id: i64,
    thread_id: i64,
    user_id: i64,
    body: &str,
    client: &Arc<dyn WhatsappClient>,
) -> laravel::Result<WhatsappMessage> {
    ensure_connection_active(firm_id).await?;
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(laravel::abort_with(422, "Informe a mensagem para envio."));
    }

    let mut thread = WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::id.eq(thread_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    if thread.is_opted_out() {
        return Err(laravel::abort_with(
            422,
            "Este contato solicitou o cancelamento de mensagens (opt-out) no WhatsApp.",
        ));
    }

    let now = laravel::now();
    if !thread.is_window_open(now.timestamp()) {
        return Err(laravel::abort_with(
            422,
            "A janela de 24 horas para mensagens livres expirou. Utilize um modelo aprovado em pt_BR.",
        ));
    }

    let to_phone = thread.phone_encrypted.as_str().to_string();
    let wamid = client.send_text(&to_phone, trimmed).await?;
    let window_expires_at = thread.window_expires_at;

    let message = create!(WhatsappMessage {
        firm_id: firm_id,
        thread_id: thread.id,
        contact_id: thread.contact_id,
        wamid: if wamid.is_empty() { None } else { Some(wamid) },
        direction: "outbound".to_string(),
        message_type: "text".to_string(),
        sender_kind: "staff".to_string(),
        sender_user_id: Some(user_id),
        body_encrypted: trimmed.to_string(),
        template_name: None,
        window_expires_at: window_expires_at,
        event_timestamp: now.clone(),
        delivery_status: "sent".to_string(),
        error_code: None,
    })
    .await?;

    update!(thread {
        last_message_at: Some(now),
        needs_human_attention: false,
    })
    .await?;

    record_activity(
        Some(firm_id),
        Some(user_id),
        "whatsapp.message.sent",
        Some("whatsapp_thread"),
        Some(thread.id),
        serde_json::json!({
            "thread_id": thread.id,
            "message_id": message.id,
        }),
    )
    .await?;

    Ok(message)
}

/// Sends an approved `pt_BR` template message (requires active opt-in and no opt-out).
pub async fn send_template_message(
    firm_id: i64,
    thread_id: i64,
    user_id: Option<i64>,
    template_name: &str,
    language_code: &str,
    body_params: &[String],
    client: &Arc<dyn WhatsappClient>,
) -> laravel::Result<WhatsappMessage> {
    ensure_connection_active(firm_id).await?;
    if language_code != "pt_BR" {
        return Err(laravel::abort_with(
            422,
            "Somente modelos aprovados no idioma pt_BR são permitidos.",
        ));
    }
    let template_name = template_name.trim();
    if template_name.is_empty() {
        return Err(laravel::abort_with(422, "Informe o nome do modelo aprovado."));
    }

    let mut thread = WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::id.eq(thread_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    if !thread.is_opted_in() {
        return Err(laravel::abort_with(
            422,
            "O envio de modelo fora da janela exige opt-in ativo e ausência de opt-out.",
        ));
    }
    if let Some(cid) = thread.contact_id
        && crate::services::channel_capture::is_whatsapp_opted_out(firm_id, cid).await?
    {
        return Err(laravel::abort_with(
            422,
            "Este contato solicitou o cancelamento de mensagens (opt-out).",
        ));
    }

    let to_phone = thread.phone_encrypted.as_str().to_string();
    let wamid = client
        .send_template(&to_phone, template_name, language_code, body_params)
        .await?;
    let now = laravel::now();
    let summary = if body_params.is_empty() {
        format!("[Modelo: {template_name}]")
    } else {
        format!("[Modelo: {template_name}] {}", body_params.join(" | "))
    };
    let window_expires_at = thread.window_expires_at;

    let message = create!(WhatsappMessage {
        firm_id: firm_id,
        thread_id: thread.id,
        contact_id: thread.contact_id,
        wamid: if wamid.is_empty() { None } else { Some(wamid) },
        direction: "outbound".to_string(),
        message_type: "template".to_string(),
        sender_kind: if user_id.is_some() {
            "staff".to_string()
        } else {
            "system".to_string()
        },
        sender_user_id: user_id,
        body_encrypted: summary,
        template_name: Some(template_name.to_string()),
        window_expires_at: window_expires_at,
        event_timestamp: now.clone(),
        delivery_status: "sent".to_string(),
        error_code: None,
    })
    .await?;

    update!(thread {
        last_message_at: Some(now),
    })
    .await?;

    Ok(message)
}

/// LGPD data-subject portability export for a contact's WhatsApp threads and messages.
pub async fn export_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedWhatsappThread>> {
    let threads = WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::contact_id.eq(Some(contact_id)))
        .order_by(WhatsappThread::id.asc())
        .get()
        .await?;

    let mut result = Vec::with_capacity(threads.len());
    for thread in threads {
        let msgs = WhatsappMessage::query()
            .filter(WhatsappMessage::firm_id.eq(firm_id) & WhatsappMessage::thread_id.eq(thread.id))
            .order_by(WhatsappMessage::event_timestamp.asc())
            .order_by(WhatsappMessage::id.asc())
            .get()
            .await?;
        let messages = msgs
            .into_iter()
            .map(|m| ExportedWhatsappMessage {
                direction: m.direction,
                message_type: m.message_type,
                sender_kind: m.sender_kind,
                body: m.body_encrypted.as_str().to_string(),
                template_name: m.template_name,
                event_timestamp: m.event_timestamp.as_second(),
            })
            .collect();
        result.push(ExportedWhatsappThread {
            thread_id: thread.id,
            phone: thread.phone_encrypted.as_str().to_string(),
            opted_in_at: thread.opted_in_at.map(|t| t.as_second()),
            opted_out_at: thread.opted_out_at.map(|t| t.as_second()),
            messages,
        });
    }
    Ok(result)
}

/// Scrubs or deletes WhatsApp data during CRM contact erasure or anonymization (ADR 0030).
pub async fn scrub_for_contact(
    firm_id: i64,
    contact_id: i64,
    erase_completely: bool,
    placeholder: &str,
) -> laravel::Result<()> {
    let threads = WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::contact_id.eq(Some(contact_id)))
        .get()
        .await?;
    let phone_hashes: Vec<String> = threads.iter().map(|t| t.phone_hash.clone()).collect();

    if erase_completely {
        db::query!(
            "DELETE FROM whatsapp_messages
             WHERE firm_id = {firm_id}
               AND (contact_id = {contact_id}
                    OR thread_id IN (SELECT id FROM whatsapp_threads WHERE firm_id = {firm_id} AND contact_id = {contact_id}))"
        )
        .delete()
        .await?;
        for hash in &phone_hashes {
            db::query!(
                "DELETE FROM whatsapp_webhook_events
                 WHERE firm_id = {firm_id} AND phone_hash = {hash}"
            )
            .delete()
            .await?;
        }
        db::query!("DELETE FROM whatsapp_threads WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
            .delete()
            .await?;
    } else {
        let scrubbed = crypt::encrypt_string(placeholder)?;
        let scrubbed_event_payload = crypt::encrypt_string(
            &serde_json::json!({
                "wamid": placeholder,
                "from": placeholder,
                "timestamp": 0,
                "message_type": "text",
                "body": placeholder,
                "profile_name": null
            })
            .to_string(),
        )?;

        db::query!(
            "UPDATE whatsapp_messages
             SET body_encrypted = {scrubbed}
             WHERE firm_id = {firm_id}
               AND (contact_id = {contact_id}
                    OR thread_id IN (SELECT id FROM whatsapp_threads WHERE firm_id = {firm_id} AND contact_id = {contact_id}))"
        )
        .update()
        .await?;

        for hash in &phone_hashes {
            db::query!(
                "UPDATE whatsapp_webhook_events
                 SET phone_hash = NULL, payload_encrypted = {scrubbed_event_payload}
                 WHERE firm_id = {firm_id} AND phone_hash = {hash}"
            )
            .update()
            .await?;
        }

        for thread in threads {
            let anonymized_hash = format!("erased:{}", thread.id);
            let tid = thread.id;
            db::query!(
                "UPDATE whatsapp_threads
                 SET phone_hash = {anonymized_hash},
                     phone_encrypted = {scrubbed},
                     contact_name_encrypted = NULL,
                     ai_intake_state_encrypted = NULL
                 WHERE firm_id = {firm_id} AND id = {tid}"
            )
            .update()
            .await?;
        }
    }
    Ok(())
}

/// Re-wraps all encrypted WhatsApp fields after `APP_KEY` rotation (`sealed:rotate-keys`).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    let mut rotated = 0_u64;

    let connections = WhatsappConnection::query().get().await?;
    for c in connections {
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

    let events = WhatsappWebhookEvent::query().get().await?;
    for ev in events {
        if !ev.payload_encrypted.uses_previous_key() {
            continue;
        }
        let payload = crypt::encrypt_string(ev.payload_encrypted.as_str())?;
        db::query!("UPDATE whatsapp_webhook_events SET payload_encrypted = {payload} WHERE id = {ev.id}")
            .update()
            .await?;
        rotated += 1;
    }

    let threads = WhatsappThread::query().get().await?;
    for t in threads {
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

    let messages = WhatsappMessage::query().get().await?;
    for m in messages {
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SweepWhatsappResult {
    pub webhook_events_deleted: u64,
    pub messages_deleted: u64,
    pub threads_deleted: u64,
    pub rate_caps_deleted: u64,
}

/// Daily retention sweep for WhatsApp data (LGPD Art. 15/16):
/// - processed webhook events older than 30 days
/// - messages and inactive threads older than 24 months (default interaction retention)
/// - hourly turn-cap buckets older than 24 hours
pub async fn sweep_expired() -> laravel::Result<SweepWhatsappResult> {
    let webhook_events_deleted = db::query!(
        "DELETE FROM whatsapp_webhook_events
         WHERE status = 'processed'
           AND COALESCE(processed_at, updated_at) < now() - INTERVAL '30 days'"
    )
    .delete()
    .await?;

    let messages_deleted = db::query!(
        "DELETE FROM whatsapp_messages
         WHERE event_timestamp < now() - INTERVAL '24 months'"
    )
    .delete()
    .await?;

    let threads_deleted = db::query!(
        "DELETE FROM whatsapp_threads t
         WHERE COALESCE(t.last_message_at, t.updated_at) < now() - INTERVAL '24 months'
           AND NOT EXISTS (
               SELECT 1 FROM whatsapp_messages m
               WHERE m.firm_id = t.firm_id AND m.thread_id = t.id
           )"
    )
    .delete()
    .await?;

    let rate_caps_deleted = db::query!(
        "DELETE FROM whatsapp_hourly_turn_caps
         WHERE bucket_start < now() - INTERVAL '24 hours'"
    )
    .delete()
    .await?;

    tracing::info!(
        webhook_events_deleted,
        messages_deleted,
        threads_deleted,
        rate_caps_deleted,
        "whatsapp retention sweep completed"
    );

    Ok(SweepWhatsappResult {
        webhook_events_deleted,
        messages_deleted,
        threads_deleted,
        rate_caps_deleted,
    })
}
