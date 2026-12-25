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

use super::media;
use super::receive::{contact_whatsapp_phone, normalize_whatsapp_phone, phone_hash_for_firm, sender_whatsapp_phone};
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

/// Finds the contact of a sender, also when the contact has the ninth digit and the number of Meta does not (#519).
async fn find_contact_by_phone(firm_id: i64, sender: &str) -> laravel::Result<PhoneMatch> {
    let comparable = sender_whatsapp_phone(sender);
    if comparable.is_empty() {
        return Ok(PhoneMatch::None);
    }
    let hit_ids = crate::services::contact_match_keys::lookup_db(
        firm_id,
        crate::support::blind_index::ContactMatchKind::PhoneWa,
        &comparable,
    )
    .await?;
    if hit_ids.is_empty() {
        return Ok(PhoneMatch::None);
    }
    let contacts = Contact::query()
        .filter(
            Contact::firm_id.eq(firm_id)
                & Contact::id.is_in(hit_ids)
                & Contact::anonymized_at.is_null()
                & Contact::phone.is_not_null(),
        )
        .order_by(Contact::id.asc())
        .get()
        .await?;
    let mut matches = Vec::new();
    for c in contacts {
        if let Some(p) = c.phone.as_deref()
            && contact_whatsapp_phone(p) == comparable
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
        let Some(firm) = ready_firm(firm_id).await? else {
            return Ok(0);
        };
        let _ = reclaim_stuck_events(firm_id).await?;

        let mut processed_count = 0_u64;
        for _ in 0..50 {
            let Some(ev) = claim_next_queued_event(firm_id).await? else {
                break;
            };
            if process_event(&firm, ev, client, gemini, llm_provider).await? {
                processed_count += 1;
            }
        }
        Ok(processed_count)
    })
    .await
}

/// The firm, unless it is missing or its WhatsApp connection is not usable.
async fn ready_firm(firm_id: i64) -> laravel::Result<Option<Firm>> {
    let Some(firm) = Firm::find(firm_id).await? else {
        return Ok(None);
    };
    let conn = WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(firm_id))
        .first()
        .await?;
    let unusable = conn.is_some_and(|c| c.status != "connected" || c.access_token_encrypted.as_str().is_empty());
    Ok((!unusable).then_some(firm))
}

/// Processes one claimed event and records its outcome; `false` when the payload was unreadable.
async fn process_event(
    firm: &Firm,
    mut ev: WhatsappWebhookEvent,
    client: &Arc<dyn WhatsappClient>,
    gemini: &Gemini,
    llm_provider: Option<&Arc<dyn LlmProvider>>,
) -> laravel::Result<bool> {
    let Ok(parsed) = serde_json::from_str::<NormalizedWebhookMessage>(ev.payload_encrypted.as_str()) else {
        update!(ev {
            status: "failed".to_string(),
            last_error: Some("Invalid encrypted payload".to_string()),
        })
        .await?;
        return Ok(false);
    };

    let result = Box::pin(process_claimed_event(firm, &parsed, client, gemini, llm_provider)).await;
    record_event_outcome(ev, result).await
}

async fn record_event_outcome(mut ev: WhatsappWebhookEvent, result: laravel::Result<()>) -> laravel::Result<bool> {
    let Err(err) = result else {
        update!(ev {
            status: "processed".to_string(),
            processed_at: Some(laravel::now()),
            last_error: None,
        })
        .await?;
        return Ok(true);
    };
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
    Err(err)
}

async fn find_or_create_thread(
    firm_id: i64,
    parsed: &NormalizedWebhookMessage,
    normalized_phone: &str,
    event_ts: Timestamp,
) -> laravel::Result<WhatsappThread> {
    let phone_hash = phone_hash_for_firm(firm_id, normalized_phone)?;
    let existing = WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::phone_hash.eq(&phone_hash))
        .first()
        .await?;
    if let Some(thread) = existing {
        return Ok(thread);
    }
    let window_expires_at =
        Timestamp::from_second(parsed.timestamp + WINDOW_SECONDS).unwrap_or_else(|_| laravel::now().timestamp());
    let profile_name = parsed
        .profile_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string);
    create!(WhatsappThread {
        firm_id: firm_id,
        contact_id: None,
        phone_hash: phone_hash,
        phone_encrypted: normalized_phone.to_string(),
        contact_name_encrypted: profile_name,
        opted_in_at: None,
        opted_out_at: None,
        window_expires_at: Some(window_expires_at),
        last_inbound_at: Some(event_ts),
        last_message_at: Some(event_ts),
        needs_human_attention: false,
        ai_intake_state_encrypted: None,
    })
    .await
}

/// The later of the stored timestamp and the event's (monotonic advance by `event_timestamp`).
fn later(existing: Option<Timestamp>, candidate: Timestamp) -> Timestamp {
    match existing {
        Some(e) if e >= candidate => e,
        _ => candidate,
    }
}

/// The thread's known contact, or a unique phone match; the flag is true when the phone is ambiguous.
async fn match_contact(
    thread: &WhatsappThread,
    firm_id: i64,
    normalized_phone: &str,
) -> laravel::Result<(Option<Contact>, bool)> {
    if let Some(cid) = thread.contact_id {
        let contact = Contact::query()
            .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(cid) & Contact::anonymized_at.is_null())
            .first()
            .await?;
        return Ok((contact, false));
    }
    Ok(match find_contact_by_phone(firm_id, normalized_phone).await? {
        PhoneMatch::Single(c) => (Some(*c), false),
        PhoneMatch::Ambiguous => (None, true),
        PhoneMatch::None => (None, false),
    })
}

/// Idempotent inbound message insert; returns the new message id when inserted (None on replay).
async fn insert_inbound_message(
    firm_id: i64,
    thread_id: i64,
    contact_id: Option<i64>,
    parsed: &NormalizedWebhookMessage,
    window_expires_at: Timestamp,
    event_ts: Timestamp,
) -> laravel::Result<Option<i64>> {
    let body_encrypted = crypt::encrypt_string(&parsed.body)?;
    let now = laravel::now();
    db::query!(
        "INSERT INTO whatsapp_messages
         (firm_id, thread_id, contact_id, wamid, direction, message_type, sender_kind, body_encrypted, window_expires_at, event_timestamp, delivery_status, created_at, updated_at)
         VALUES ({firm_id}, {thread_id}, {contact_id}, {parsed.wamid}, 'inbound', {parsed.message_type}, 'contact', {body_encrypted}, {window_expires_at}, {event_ts}, 'received', {now}, {now})
         ON CONFLICT (firm_id, wamid) DO NOTHING
         RETURNING id"
    )
    .scalar::<i64>()
    .await
}

/// Mirrors the opt-out into consents and confirms it to the sender.
async fn acknowledge_opt_out(
    firm_id: i64,
    thread: &WhatsappThread,
    matched_contact: Option<&Contact>,
    client: &Arc<dyn WhatsappClient>,
) -> laravel::Result<()> {
    if let Some(contact) = matched_contact {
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
        event_timestamp: laravel::now(),
        delivery_status: "sent".to_string(),
        error_code: None,
    })
    .await?;
    Ok(())
}

/// Extends the 24-hour window, stamps the thread and stores the inbound message (plus media if present).
async fn record_inbound(
    firm_id: i64,
    thread: &mut WhatsappThread,
    contact_id: Option<i64>,
    parsed: &NormalizedWebhookMessage,
    event_ts: Timestamp,
    client: &Arc<dyn WhatsappClient>,
) -> laravel::Result<()> {
    let new_window_exp =
        Timestamp::from_second(parsed.timestamp + WINDOW_SECONDS).unwrap_or_else(|_| laravel::now().timestamp());
    // A message after the window closed opens a new one, which may get its own fixed answer (#519).
    if thread.window_expires_at.is_some_and(|expires| expires < event_ts) {
        assistant::release_window_answer(firm_id, thread.id).await?;
    }
    let best_window = later(thread.window_expires_at, new_window_exp);
    let (best_inbound, best_msg) = (
        later(thread.last_inbound_at, event_ts),
        later(thread.last_message_at, event_ts),
    );
    update!(thread {
        contact_id: contact_id,
        window_expires_at: Some(best_window),
        last_inbound_at: Some(best_inbound),
        last_message_at: Some(best_msg),
    })
    .await?;
    if let Some(msg_id) = insert_inbound_message(firm_id, thread.id, contact_id, parsed, best_window, event_ts).await? {
        media::ingest_inbound_media(firm_id, msg_id, contact_id, parsed, client).await?;
    }
    Ok(())
}

/// Records the opt-out keyword on the thread and acknowledges it.
async fn opt_out(
    firm_id: i64,
    mut thread: WhatsappThread,
    contact: Option<&Contact>,
    event_ts: Timestamp,
    client: &Arc<dyn WhatsappClient>,
) -> laravel::Result<()> {
    update!(thread {
        opted_out_at: Some(event_ts),
    })
    .await?;
    acknowledge_opt_out(firm_id, &thread, contact, client).await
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
    let normalized_phone = normalize_whatsapp_phone(&parsed.from);

    let mut thread = find_or_create_thread(firm_id, parsed, &normalized_phone, event_ts).await?;
    let (matched_contact, ambiguous_phone) = match_contact(&thread, firm_id, &normalized_phone).await?;
    let contact_id = matched_contact.as_ref().map(|c| c.id);
    record_inbound(firm_id, &mut thread, contact_id, parsed, event_ts, client).await?;

    if is_opt_out_keyword(&parsed.body) {
        return opt_out(firm_id, thread, matched_contact.as_ref(), event_ts, client).await;
    }
    if thread.is_opted_out() {
        return assistant::flag_post_opt_out_inbound(firm_id, &mut thread).await;
    }
    let now = laravel::now().timestamp();
    let verified = !ambiguous_phone;
    let (wamid, body) = (&parsed.wamid, &parsed.body);
    assistant::handle_inbound(
        firm,
        &mut thread,
        matched_contact.as_ref(),
        verified,
        wamid,
        body,
        now,
        client,
        gemini,
        llm_provider,
    )
    .await
}
