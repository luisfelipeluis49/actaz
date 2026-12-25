use crate::models::{Firm, Task, WhatsappMessage, WhatsappThread};
use crate::services::whatsapp::{WhatsappClient, sender};
use laravel::model::{create, update};
use laravel::time::Timestamp;
use std::sync::Arc;

use super::MAX_ASSISTANT_TURNS_PER_HOUR;
use super::waiting::mark_waiting;

pub fn deterministic_privacy_notice(firm: &Firm) -> String {
    let contact_hint = firm
        .public_site_identity
        .as_ref()
        .and_then(|id| {
            id.revocation_email
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| id.revocation_phone.as_deref().filter(|s| !s.trim().is_empty()))
        })
        .or_else(|| firm.whatsapp_number.as_deref().filter(|s| !s.trim().is_empty()))
        .unwrap_or("nossos canais de atendimento");

    format!(
        "Olá! Este atendimento inicial de {} utiliza um assistente de inteligência artificial, e os dados enviados \
         podem ser processados por provedor terceirizado de IA apenas para triagem. Consulte nossa política de \
         privacidade (/privacidade) ou exerça seus direitos LGPD via {contact_hint}. \
         Responda para confirmar e continuar, ou envie SAIR para cancelar.",
        firm.name
    )
}

pub(super) async fn claim_hourly_assistant_turn(
    firm_id: i64,
    phone_hash: &str,
    now: Timestamp,
) -> laravel::Result<bool> {
    let bucket_epoch = now.as_second() - now.as_second().rem_euclid(3600);
    let bucket_start = Timestamp::from_second(bucket_epoch).unwrap_or(now);
    let count = laravel::db::query!(
        "INSERT INTO whatsapp_hourly_turn_caps (firm_id, phone_hash, bucket_start, turn_count)
         VALUES ({firm_id}, {phone_hash}, {bucket_start}, 1)
         ON CONFLICT (firm_id, phone_hash, bucket_start)
         DO UPDATE SET turn_count = whatsapp_hourly_turn_caps.turn_count + 1
         WHERE whatsapp_hourly_turn_caps.turn_count < {MAX_ASSISTANT_TURNS_PER_HOUR}
         RETURNING turn_count"
    )
    .scalar::<i32>()
    .await?;
    Ok(count.is_some())
}

/// The one fixed answer when no assistant replies: the message arrived and a person will answer (#519).
/// It keeps the address for requests about personal data, which have their own path.
pub fn deterministic_fallback_message(firm: &Firm) -> String {
    let received = format!(
        "Olá! Recebemos sua mensagem em {}. Uma pessoa da nossa equipe vai responder por aqui.",
        firm.name
    );
    match privacy_channel(firm) {
        Some(channel) => format!("{received} Para pedidos sobre seus dados pessoais, {channel}."),
        None => received,
    }
}

fn privacy_channel(firm: &Firm) -> Option<String> {
    let identity = firm.public_site_identity.as_ref()?;
    let filled = |value: &Option<String>| value.clone().filter(|text| !text.trim().is_empty());
    filled(&identity.revocation_email)
        .map(|email| format!("escreva para {email}"))
        .or_else(|| filled(&identity.revocation_phone).map(|phone| format!("ligue para {phone}")))
}

pub(super) async fn send_assistant_reply(
    firm_id: i64,
    thread: &mut WhatsappThread,
    body: &str,
    message_type: &str,
    sender_kind: &str,
    now: Timestamp,
    client: &Arc<dyn WhatsappClient>,
) -> laravel::Result<()> {
    if thread.is_opted_out() || !thread.is_window_open(now) {
        return Ok(());
    }
    let contact_id = sender::message_owner(thread).await?;
    let wamid = client.send_text(thread.phone_encrypted.as_str(), body).await?;

    create!(WhatsappMessage {
        firm_id: firm_id,
        thread_id: thread.id,
        contact_id: contact_id,
        wamid: if wamid.is_empty() { None } else { Some(wamid) },
        direction: "outbound".to_string(),
        message_type: message_type.to_string(),
        sender_kind: sender_kind.to_string(),
        sender_user_id: None,
        body_encrypted: body.to_string(),
        template_name: None,
        window_expires_at: thread.window_expires_at,
        event_timestamp: now,
        delivery_status: "sent".to_string(),
        error_code: None,
    })
    .await?;

    update!(thread {
        last_message_at: Some(now),
    })
    .await?;

    Ok(())
}

pub(super) async fn create_handover_task(
    firm_id: i64,
    thread: &mut WhatsappThread,
    reason: &str,
) -> laravel::Result<()> {
    if !mark_waiting(firm_id, thread).await? {
        return Ok(());
    }

    let contact_label = thread
        .contact_name_encrypted
        .as_ref()
        .map(|n| n.as_str().to_string())
        .unwrap_or_else(|| "Contato WhatsApp".to_string());

    create!(Task {
        firm_id: firm_id,
        legal_case_id: None,
        assignee_id: None,
        area: "crm".to_string(),
        title: format!("Atendimento WhatsApp: {contact_label}"),
        description: Some(format!(
            "Solicitação de atendimento humano via WhatsApp (conversa #{}). Motivo: {reason}",
            thread.id
        )),
        status: "todo".to_string(),
        due_on: None,
        priority: "high".to_string(),
        created_by_id: None,
    })
    .await?;

    Ok(())
}

/// Flags an inbound message received after opt-out for staff review (no reply, no LLM).
pub async fn flag_post_opt_out_inbound(firm_id: i64, thread: &mut WhatsappThread) -> laravel::Result<()> {
    create_handover_task(
        firm_id,
        thread,
        "Nova mensagem recebida após opt-out (PARAR/SAIR) no WhatsApp.",
    )
    .await
}
