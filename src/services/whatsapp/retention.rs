use std::sync::Arc;

use laravel::model::{create, update};
use laravel::time::{Timestamp, ZonedDateTime};
use serde::Serialize;

use crate::models::{WhatsappConnection, WhatsappMessage, WhatsappThread, record_activity};

use super::WhatsappClient;
use super::assistant;
use super::sender;
use super::templates;

mod rotation;
mod scrub;
mod sweep;

pub use rotation::{recompute_phone_hashes, rotate_encrypted_fields};
pub use scrub::scrub_for_contact;
pub use sweep::{SweepWhatsappResult, sweep_expired};

#[derive(Clone, Debug, Serialize)]
pub struct ExportedWhatsappMessage {
    pub direction: String,
    pub message_type: String,
    pub sender_kind: String,
    pub body: String,
    pub template_name: Option<String>,
    pub media_mime_type: Option<String>,
    pub media_status: Option<String>,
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

/// Loads a thread of the firm or fails with 404.
async fn find_thread(firm_id: i64, thread_id: i64) -> laravel::Result<WhatsappThread> {
    WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::id.eq(thread_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Fields that differ between the outbound message kinds (free text vs template).
struct Outbound {
    wamid: String,
    message_type: &'static str,
    sender_kind: &'static str,
    sender_user_id: Option<i64>,
    body: String,
    template_name: Option<String>,
}

async fn store_outbound(
    firm_id: i64,
    thread: &WhatsappThread,
    outbound: Outbound,
    now: &ZonedDateTime,
) -> laravel::Result<WhatsappMessage> {
    let wamid = Some(outbound.wamid).filter(|w| !w.is_empty());
    let contact_id = sender::message_owner(thread).await?;
    create!(WhatsappMessage {
        firm_id: firm_id,
        thread_id: thread.id,
        contact_id: contact_id,
        wamid: wamid,
        direction: "outbound".to_string(),
        message_type: outbound.message_type.to_string(),
        sender_kind: outbound.sender_kind.to_string(),
        sender_user_id: outbound.sender_user_id,
        body_encrypted: outbound.body,
        template_name: outbound.template_name,
        window_expires_at: thread.window_expires_at,
        event_timestamp: now.clone(),
        delivery_status: "sent".to_string(),
        error_code: None,
        vault_document_id: None,
        media_mime_type: None,
        media_status: None,
    })
    .await
}

fn ensure_manual_reply_allowed(thread: &WhatsappThread, now_ts: Timestamp) -> laravel::Result<()> {
    if thread.is_opted_out() {
        return Err(laravel::abort_with(
            422,
            "Este contato solicitou o cancelamento de mensagens (opt-out) no WhatsApp.",
        ));
    }
    if !thread.is_window_open(now_ts) {
        return Err(laravel::abort_with(
            422,
            "A janela de 24 horas para mensagens livres expirou. Utilize um modelo aprovado em pt_BR.",
        ));
    }
    Ok(())
}

async fn log_message_sent(
    firm_id: i64,
    user_id: i64,
    thread: &WhatsappThread,
    message: &WhatsappMessage,
) -> laravel::Result<()> {
    let details = serde_json::json!({ "thread_id": thread.id, "message_id": message.id });
    let subject = Some("whatsapp_thread");
    let action = "whatsapp.message.sent";
    record_activity(Some(firm_id), Some(user_id), action, subject, Some(thread.id), details).await?;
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
    let mut thread = find_thread(firm_id, thread_id).await?;
    let now = laravel::now();
    ensure_manual_reply_allowed(&thread, now.timestamp())?;

    let to_phone = thread.phone_encrypted.as_str().to_string();
    let wamid = client.send_text(&to_phone, trimmed).await?;
    let outbound = Outbound {
        wamid,
        message_type: "text",
        sender_kind: "staff",
        sender_user_id: Some(user_id),
        body: trimmed.to_string(),
        template_name: None,
    };
    let message = store_outbound(firm_id, &thread, outbound, &now).await?;
    // A person answered in this window: no fixed answer follows.
    assistant::claim_window_answer(firm_id, thread_id, now.timestamp()).await?;
    update!(thread {
        last_message_at: Some(now),
        needs_human_attention: false,
    })
    .await?;

    log_message_sent(firm_id, user_id, &thread, &message).await?;
    Ok(message)
}

/// Template sends outside the window need an active opt-in and no opt-out on the contact.
async fn ensure_template_allowed(firm_id: i64, thread: &WhatsappThread) -> laravel::Result<()> {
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
    Ok(())
}

async fn log_template_sent(
    firm_id: i64,
    user_id: Option<i64>,
    thread: &WhatsappThread,
    message: &WhatsappMessage,
    template_name: &str,
) -> laravel::Result<()> {
    let details = serde_json::json!({
        "thread_id": thread.id,
        "message_id": message.id,
        "template_name": template_name,
        "language": templates::TEMPLATE_LANGUAGE_PT_BR,
    });
    record_activity(
        Some(firm_id),
        user_id,
        "whatsapp.template.sent",
        Some("whatsapp_thread"),
        Some(thread.id),
        details,
    )
    .await?;
    Ok(())
}

/// Sends an approved `pt_BR` Utility template message (requires active opt-in and no opt-out).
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
    let (spec, sanitized_params) = templates::validate_template_send(template_name, language_code, body_params)?;
    let mut thread = find_thread(firm_id, thread_id).await?;
    ensure_template_allowed(firm_id, &thread).await?;

    let to_phone = thread.phone_encrypted.as_str().to_string();
    let wamid = client
        .send_template(&to_phone, spec.name, spec.language, &sanitized_params)
        .await?;
    let now = laravel::now();
    let summary = format_template_summary(spec.name, &sanitized_params);
    let outbound = Outbound {
        wamid,
        message_type: "template",
        sender_kind: if user_id.is_some() { "staff" } else { "system" },
        sender_user_id: user_id,
        body: summary,
        template_name: Some(spec.name.to_string()),
    };
    let message = store_outbound(firm_id, &thread, outbound, &now).await?;
    update!(thread {
        last_message_at: Some(now),
    })
    .await?;
    log_template_sent(firm_id, user_id, &thread, &message, spec.name).await?;
    Ok(message)
}

/// Persists an already-accepted system Utility template message and audits it (IDs only).
pub async fn record_system_template_sent(
    firm_id: i64,
    thread_id: i64,
    wamid: String,
    template_name: &str,
    sanitized_params: &[String],
) -> laravel::Result<WhatsappMessage> {
    let mut thread = find_thread(firm_id, thread_id).await?;
    let now = laravel::now();
    let summary = format_template_summary(template_name, sanitized_params);
    let outbound = Outbound {
        wamid,
        message_type: "template",
        sender_kind: "system",
        sender_user_id: None,
        body: summary,
        template_name: Some(template_name.to_string()),
    };
    let message = store_outbound(firm_id, &thread, outbound, &now).await?;
    update!(thread {
        last_message_at: Some(now),
    })
    .await?;
    log_template_sent(firm_id, None, &thread, &message, template_name).await?;
    Ok(message)
}

fn format_template_summary(template_name: &str, params: &[String]) -> String {
    if params.is_empty() {
        format!("[Modelo: {template_name}]")
    } else {
        format!("[Modelo: {template_name}] {}", params.join(" | "))
    }
}

/// The conversations with messages of the contact: their own, and those of a number that they have now.
async fn threads_with_messages_of(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<WhatsappThread>> {
    let ids: Vec<i64> = laravel::db::query!(
        "SELECT id FROM whatsapp_threads WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         UNION SELECT thread_id FROM whatsapp_messages WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .map(|(id,)| id)
    .collect();
    WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::id.is_in(ids))
        .order_by(WhatsappThread::id.asc())
        .get()
        .await
}

/// The messages of the thread that are the contact's. One without a contact is theirs from before the number left them.
async fn messages_of(thread: &WhatsappThread, contact_id: i64) -> laravel::Result<Vec<WhatsappMessage>> {
    let is_theirs = thread.contact_id == Some(contact_id);
    let until = sender::first_departure(thread, contact_id).await?.unwrap_or(i64::MAX);
    let messages = WhatsappMessage::query()
        .filter(WhatsappMessage::firm_id.eq(thread.firm_id) & WhatsappMessage::thread_id.eq(thread.id))
        .order_by(WhatsappMessage::event_timestamp.asc())
        .order_by(WhatsappMessage::id.asc())
        .get()
        .await?;
    Ok(messages
        .into_iter()
        .filter(|m| m.contact_id == Some(contact_id) || (is_theirs && m.contact_id.is_none() && m.id <= until))
        .collect())
}

/// LGPD data-subject portability export for a contact's WhatsApp threads and messages.
pub async fn export_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedWhatsappThread>> {
    let threads = threads_with_messages_of(firm_id, contact_id).await?;
    let mut result = Vec::with_capacity(threads.len());
    for thread in threads {
        let msgs = messages_of(&thread, contact_id).await?;
        let messages = msgs
            .into_iter()
            .map(|m| ExportedWhatsappMessage {
                direction: m.direction,
                message_type: m.message_type,
                sender_kind: m.sender_kind,
                body: m.body_encrypted.as_str().to_string(),
                template_name: m.template_name,
                media_mime_type: m.media_mime_type,
                media_status: m.media_status,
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
