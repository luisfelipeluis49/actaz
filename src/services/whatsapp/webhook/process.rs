use crate::config::services::Gemini;
use crate::models::{Contact, Firm, WhatsappConnection, WhatsappMessage, WhatsappThread, WhatsappWebhookEvent};
use crate::services::agents::LlmProvider;
use crate::services::channel_capture;
use crate::services::whatsapp::WhatsappClient;
use crate::services::whatsapp::assistant;
use laravel::crypt;
use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use std::sync::Arc;

use super::receive::{normalize_whatsapp_phone, phone_hash_for_firm};
use super::{MAX_WEBHOOK_ATTEMPTS, NormalizedWebhookMessage, STUCK_PROCESSING_SECONDS, WINDOW_SECONDS};

fn fold_pt_accents(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'A',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'E',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'O',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
            'ç' | 'Ç' => 'C',
            other => other.to_ascii_uppercase(),
        })
        .collect()
}

pub fn is_opt_out_keyword(body: &str) -> bool {
    let trimmed = body.trim_matches(|c: char| !c.is_alphanumeric());
    if trimmed.is_empty() {
        return false;
    }
    let normalized = fold_pt_accents(trimmed);
    matches!(
        normalized.as_str(),
        "SAIR" | "PARAR" | "STOP" | "CANCELAR" | "DESCADASTRAR"
    )
}

enum PhoneMatch {
    None,
    Single(Box<Contact>),
    Ambiguous,
}

async fn find_contact_by_phone(firm_id: i64, normalized_phone: &str) -> laravel::Result<PhoneMatch> {
    if normalized_phone.is_empty() {
        return Ok(PhoneMatch::None);
    }
    let contacts = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::anonymized_at.is_null() & Contact::phone.is_not_null())
        .order_by(Contact::id.asc())
        .get()
        .await?;
    let mut matches = Vec::new();
    for c in contacts {
        if let Some(p) = c.phone.as_deref()
            && normalize_whatsapp_phone(p) == normalized_phone
        {
            matches.push(c);
            if matches.len() > 1 {
                return Ok(PhoneMatch::Ambiguous);
            }
        }
    }
    Ok(match matches.into_iter().next() {
        Some(c) => PhoneMatch::Single(Box::new(c)),
        None => PhoneMatch::None,
    })
}

/// Reclaims webhook events stuck in `'processing'` for more than 10 minutes.
/// Events that already reached `MAX_WEBHOOK_ATTEMPTS` are marked `'failed'`; others return to `'queued'`.
pub async fn reclaim_stuck_events(firm_id: i64) -> laravel::Result<u64> {
    let cutoff = Timestamp::from_second(laravel::now().timestamp().as_second() - STUCK_PROCESSING_SECONDS)
        .unwrap_or_else(|_| laravel::now().timestamp());
    db::query!(
        "UPDATE whatsapp_webhook_events
         SET status = 'failed',
             last_error = COALESCE(last_error, 'Processing timed out after maximum attempts'),
             updated_at = now()
         WHERE firm_id = {firm_id}
           AND status = 'processing'
           AND updated_at < {cutoff}
           AND attempts >= {MAX_WEBHOOK_ATTEMPTS}"
    )
    .update()
    .await?;

    let reclaimed = db::query!(
        "UPDATE whatsapp_webhook_events
         SET status = 'queued',
             updated_at = now()
         WHERE firm_id = {firm_id}
           AND status = 'processing'
           AND updated_at < {cutoff}
           AND attempts < {MAX_WEBHOOK_ATTEMPTS}"
    )
    .update()
    .await?;
    Ok(reclaimed)
}

/// Atomically claims the next queued webhook event for `firm_id` ordered by `event_timestamp`.
pub async fn claim_next_queued_event(firm_id: i64) -> laravel::Result<Option<WhatsappWebhookEvent>> {
    let now = laravel::now();
    let id_opt = db::transaction(async |tx| {
        tx.query(
            "UPDATE whatsapp_webhook_events
             SET status = 'processing', attempts = attempts + 1, updated_at = $2
             WHERE id = (
                 SELECT id FROM whatsapp_webhook_events
                 WHERE firm_id = $1 AND status = 'queued'
                 ORDER BY event_timestamp ASC, id ASC
                 LIMIT 1
                 FOR UPDATE SKIP LOCKED
             )
             AND firm_id = $1 AND status = 'queued'
             RETURNING id",
        )
        .bind(firm_id)
        .bind(now)
        .scalar::<i64>()
        .await
    })
    .await?;

    match id_opt {
        Some(id) => WhatsappWebhookEvent::find(id).await,
        None => Ok(None),
    }
}

/// Atomically claims a specific queued webhook event by `(firm_id, event_id)`.
/// Returns `Ok(None)` if already claimed, processed, or missing.
pub async fn claim_event_by_id(firm_id: i64, event_id: i64) -> laravel::Result<Option<WhatsappWebhookEvent>> {
    let now = laravel::now();
    let claimed_id = db::query!(
        "UPDATE whatsapp_webhook_events
         SET status = 'processing', attempts = attempts + 1, updated_at = {now}
         WHERE id = {event_id} AND firm_id = {firm_id} AND status = 'queued'
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;

    match claimed_id {
        Some(id) => WhatsappWebhookEvent::find(id).await,
        None => Ok(None),
    }
}

fn truncate_error(msg: &str) -> String {
    msg.chars().take(250).collect()
}

/// Processes queued webhook events for `firm_id` ordered by `event_timestamp` (#61, ADR 0060).
pub async fn process_pending_for_firm(
    firm_id: i64,
    client: &Arc<dyn WhatsappClient>,
    gemini: &Gemini,
    llm_provider: Option<&Arc<dyn LlmProvider>>,
) -> laravel::Result<u64> {
    Box::pin(async move {
        let Some(firm) = Firm::find(firm_id).await? else {
            return Ok(0);
        };

        if let Some(conn) = WhatsappConnection::query()
            .filter(WhatsappConnection::firm_id.eq(firm_id))
            .first()
            .await?
            && (conn.status != "connected" || conn.access_token_encrypted.as_str().is_empty())
        {
            return Ok(0);
        }

        let _ = reclaim_stuck_events(firm_id).await?;

        let mut processed_count = 0_u64;

        for _ in 0..50 {
            let Some(mut ev) = claim_next_queued_event(firm_id).await? else {
                break;
            };

            let parsed: NormalizedWebhookMessage = match serde_json::from_str(ev.payload_encrypted.as_str()) {
                Ok(v) => v,
                Err(_) => {
                    update!(ev {
                        status: "failed".to_string(),
                        last_error: Some("Invalid encrypted payload".to_string()),
                    })
                    .await?;
                    continue;
                }
            };

            let outcome = Box::pin(process_claimed_event(&firm, &parsed, client, gemini, llm_provider)).await;

            match outcome {
                Ok(()) => {
                    update!(ev {
                        status: "processed".to_string(),
                        processed_at: Some(laravel::now()),
                        last_error: None,
                    })
                    .await?;
                    processed_count += 1;
                }
                Err(err) => {
                    let next_status = if ev.attempts >= MAX_WEBHOOK_ATTEMPTS {
                        "failed"
                    } else {
                        "queued"
                    };
                    let err_msg = truncate_error(&err.to_string());
                    update!(ev {
                        status: next_status.to_string(),
                        last_error: Some(err_msg),
                    })
                    .await?;
                    return Err(err);
                }
            }
        }

        Ok(processed_count)
    })
    .await
}

async fn process_claimed_event(
    firm: &Firm,
    parsed: &NormalizedWebhookMessage,
    client: &Arc<dyn WhatsappClient>,
    gemini: &Gemini,
    llm_provider: Option<&Arc<dyn LlmProvider>>,
) -> laravel::Result<()> {
    let firm_id = firm.id;

    let event_ts = Timestamp::from_second(parsed.timestamp).unwrap_or_else(|_| laravel::now().timestamp());
    let new_window_exp =
        Timestamp::from_second(parsed.timestamp + WINDOW_SECONDS).unwrap_or_else(|_| laravel::now().timestamp());

    let normalized_phone = normalize_whatsapp_phone(&parsed.from);
    let phone_hash = phone_hash_for_firm(firm_id, &normalized_phone);

    let mut thread = match WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::phone_hash.eq(&phone_hash))
        .first()
        .await?
    {
        Some(t) => t,
        None => {
            let profile_name = parsed
                .profile_name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string);
            create!(WhatsappThread {
                firm_id: firm_id,
                contact_id: None,
                phone_hash: phone_hash.clone(),
                phone_encrypted: normalized_phone.clone(),
                contact_name_encrypted: profile_name,
                opted_in_at: None,
                opted_out_at: None,
                window_expires_at: Some(new_window_exp),
                last_inbound_at: Some(event_ts),
                last_message_at: Some(event_ts),
                needs_human_attention: false,
                ai_intake_state_encrypted: None,
            })
            .await?
        }
    };

    // Monotonically advance window_expires_at and timestamps by event_timestamp.
    let best_window = match thread.window_expires_at.as_ref() {
        Some(existing) if existing >= &new_window_exp => *existing,
        _ => new_window_exp,
    };
    let best_inbound = match thread.last_inbound_at.as_ref() {
        Some(existing) if existing >= &event_ts => *existing,
        _ => event_ts,
    };
    let best_msg = match thread.last_message_at.as_ref() {
        Some(existing) if existing >= &event_ts => *existing,
        _ => event_ts,
    };

    let (matched_contact, ambiguous_phone) = if let Some(cid) = thread.contact_id {
        let contact = Contact::query()
            .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(cid) & Contact::anonymized_at.is_null())
            .first()
            .await?;
        (contact, false)
    } else {
        match find_contact_by_phone(firm_id, &normalized_phone).await? {
            PhoneMatch::Single(c) => (Some(*c), false),
            PhoneMatch::Ambiguous => (None, true),
            PhoneMatch::None => (None, false),
        }
    };

    let contact_id = matched_contact.as_ref().map(|c| c.id);
    update!(thread {
        contact_id: contact_id,
        window_expires_at: Some(best_window),
        last_inbound_at: Some(best_inbound),
        last_message_at: Some(best_msg),
    })
    .await?;

    // Idempotent message insert.
    let body_encrypted = crypt::encrypt_string(&parsed.body)?;
    let now = laravel::now();
    db::query!(
                "INSERT INTO whatsapp_messages
                 (firm_id, thread_id, contact_id, wamid, direction, message_type, sender_kind, body_encrypted, window_expires_at, event_timestamp, delivery_status, created_at, updated_at)
                 VALUES ({firm_id}, {thread.id}, {contact_id}, {parsed.wamid}, 'inbound', {parsed.message_type}, 'contact', {body_encrypted}, {best_window}, {event_ts}, 'received', {now}, {now})
                 ON CONFLICT (firm_id, wamid) DO NOTHING"
            )
            .statement()
            .await?;

    if is_opt_out_keyword(&parsed.body) {
        update!(thread {
            opted_out_at: Some(event_ts),
        })
        .await?;
        if let Some(contact) = &matched_contact {
            channel_capture::mirror_whatsapp_opt_out(firm_id, contact.id, "whatsapp", None).await?;
        }
        let ack = "Entendido. Você optou por não receber mais mensagens automáticas por este canal.";
        let to_phone = thread.phone_encrypted.as_str().to_string();
        let wamid = client.send_text(&to_phone, ack).await?;
        create!(WhatsappMessage {
            firm_id: firm_id,
            thread_id: thread.id,
            contact_id: thread.contact_id,
            wamid: if wamid.is_empty() { None } else { Some(wamid) },
            direction: "outbound".to_string(),
            message_type: "text".to_string(),
            sender_kind: "system".to_string(),
            sender_user_id: None,
            body_encrypted: ack.to_string(),
            template_name: None,
            window_expires_at: thread.window_expires_at,
            event_timestamp: now.clone(),
            delivery_status: "sent".to_string(),
            error_code: None,
        })
        .await?;
    } else if thread.is_opted_out() {
        assistant::flag_post_opt_out_inbound(firm_id, &mut thread).await?;
    } else {
        assistant::handle_inbound(
            firm,
            &mut thread,
            matched_contact.as_ref(),
            !ambiguous_phone,
            &parsed.wamid,
            &parsed.body,
            now.timestamp(),
            client,
            gemini,
            llm_provider,
        )
        .await?;
    }

    Ok(())
}
