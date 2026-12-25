use crate::models::{Contact, WhatsappThread};
use crate::services::agent_runtime::PortalVisibleCase;
use crate::services::channel_capture::{self, CaptureChannel, CaptureOutcome, CapturePayload, CaptureSender};
use crate::services::contact_intake::ConsentChoices;
use crate::services::whatsapp::sender;
use crate::services::whatsapp::webhook::sender_phone_for_contact;
use laravel::model::update;
use serde_json::{Value, json};

#[allow(clippy::too_many_arguments)]
pub(super) async fn ensure_intake_lead(
    firm_id: i64,
    thread: &mut WhatsappThread,
    wamid: &str,
    phone_verified: bool,
    privacy_acknowledged: bool,
    consent_text_version: Option<String>,
    name: Option<&str>,
    subject: Option<&str>,
    urgency: Option<&str>,
    raw_message: &str,
    needs_human_reply: bool,
) -> laravel::Result<bool> {
    let outcome = channel_capture::capture(
        firm_id,
        CaptureChannel::Whatsapp,
        lead_sender(thread, name, phone_verified),
        CapturePayload {
            entry_point: Some(format!("whatsapp_thread:{}", thread.id)),
            external_id: Some(wamid.to_owned()),
            subject: subject.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string),
            description: Some(lead_description(urgency, raw_message)),
            interaction_kind: Some("whatsapp".to_owned()),
            privacy_acknowledged,
            consents: ConsentChoices {
                sensitive_data: false,
                newsletter: false,
                text_version: consent_text_version,
            },
            whatsapp_thread_id: Some(thread.id),
            needs_human_reply,
            ..Default::default()
        },
    )
    .await?;
    link_captured(firm_id, thread, &outcome).await
}

/// Links the thread to the captured contact; `false` when the capture was dropped by the cap.
async fn link_captured(firm_id: i64, thread: &mut WhatsappThread, outcome: &CaptureOutcome) -> laravel::Result<bool> {
    if outcome.dropped_by_cap || outcome.contact_id <= 0 {
        tracing::info!(firm_id, thread_id = thread.id, "whatsapp.intake.dropped_by_cap");
        return Ok(false);
    }
    link_thread_to_contact(firm_id, thread, outcome.contact_id).await?;
    Ok(true)
}

fn lead_sender(thread: &WhatsappThread, name: Option<&str>, phone_verified: bool) -> CaptureSender {
    let fallback_name = thread
        .contact_name_encrypted
        .as_ref()
        .map(|n| n.as_str().to_string())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Lead WhatsApp".to_string());
    let lead_name = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(fallback_name);
    CaptureSender {
        name: Some(lead_name),
        // The contact gets the number people dial. The thread keeps the one Meta sent, and answers go there.
        phone: sender_phone_for_contact(thread.phone_encrypted.as_str()),
        phone_verified,
        ..Default::default()
    }
}

fn lead_description(urgency: Option<&str>, raw_message: &str) -> String {
    match urgency.map(str::trim).filter(|s| !s.is_empty()) {
        Some(urg) => format!("Urgência: {urg}\n\nMensagem: {raw_message}"),
        None => raw_message.to_string(),
    }
}

async fn link_thread_to_contact(firm_id: i64, thread: &mut WhatsappThread, contact_id: i64) -> laravel::Result<()> {
    if thread.contact_id.is_some_and(|linked| linked != contact_id) {
        // The number left the linked contact. Staff keep the conversation where it is.
        return sender::give_new_messages_to(thread, contact_id).await;
    }
    if thread.contact_id != Some(contact_id) {
        update!(thread {
            contact_id: Some(contact_id),
        })
        .await?;
    }
    laravel::db::query!(
        "UPDATE whatsapp_messages
         SET contact_id = {contact_id}
         WHERE firm_id = {firm_id} AND thread_id = {thread.id} AND contact_id IS NULL"
    )
    .update()
    .await?;
    Ok(())
}

pub(super) async fn record_known_contact_capture(
    firm_id: i64,
    thread: &WhatsappThread,
    contact: &Contact,
    wamid: &str,
    inbound_text: &str,
    needs_human_reply: bool,
) -> laravel::Result<()> {
    channel_capture::capture(
        firm_id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            contact_id: Some(contact.id),
            name: Some(contact.name.clone()),
            email: contact.email.clone(),
            email_verified: contact.email.is_some(),
            phone: sender_phone_for_contact(thread.phone_encrypted.as_str()),
            phone_verified: true,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some(format!("whatsapp_thread:{}", thread.id)),
            external_id: Some(wamid.to_owned()),
            description: Some(inbound_text.to_owned()),
            interaction_kind: Some("whatsapp".to_owned()),
            whatsapp_thread_id: Some(thread.id),
            needs_human_reply,
            ..Default::default()
        },
    )
    .await?;
    Ok(())
}

pub(super) fn known_client_response_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "reply": { "type": "string" },
            "handover": { "type": "boolean" },
            "confidence": { "type": "string", "enum": ["high", "low"] }
        },
        "required": ["reply", "handover", "confidence"],
        "additionalProperties": false
    })
}

pub(super) fn intake_response_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "reply": { "type": "string" },
            "name": { "type": ["string", "null"] },
            "subject": { "type": ["string", "null"] },
            "urgency": { "type": ["string", "null"] },
            "handover": { "type": "boolean" },
            "confidence": { "type": "string", "enum": ["high", "low"] }
        },
        "required": ["reply", "handover", "confidence"],
        "additionalProperties": false
    })
}

/// One wording for every client, also for one without a case: it must not tell the model that something is kept from it.
pub(super) fn build_portal_context_prompt(cases: &[PortalVisibleCase]) -> String {
    let json_text = serde_json::to_string_pretty(cases).unwrap_or_else(|_| "[]".to_string());
    format!("Dados de processos do cliente que você pode usar (a lista pode estar incompleta):\n{json_text}")
}
