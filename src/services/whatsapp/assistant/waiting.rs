//! A conversation that waits for a person, and the one fixed answer of each 24-hour window (#519, ADR 0060).

use crate::models::{MANAGE_WHATSAPP_PERMISSION, WhatsappThread};
use crate::services::notifications::{self, NotificationCategory, NotifyPayload, events};
use laravel::time::Timestamp;

/// Sets `needs_human_attention`; `false` when it was already set. Tells nobody.
pub(super) async fn claim_human_attention(firm_id: i64, thread: &mut WhatsappThread) -> laravel::Result<bool> {
    if thread.needs_human_attention {
        return Ok(false);
    }
    let claimed = laravel::db::query!(
        "UPDATE whatsapp_threads
         SET needs_human_attention = true, updated_at = now()
         WHERE firm_id = {firm_id} AND id = {thread.id} AND needs_human_attention = false
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    thread.needs_human_attention = true;
    Ok(claimed.is_some())
}

/// Marks the conversation as waiting and, when it was not yet, tells the people who handle the inbox.
pub(super) async fn mark_waiting(firm_id: i64, thread: &mut WhatsappThread) -> laravel::Result<bool> {
    if !claim_human_attention(firm_id, thread).await? {
        return Ok(false);
    }
    notify_inbox(firm_id, thread.id).await?;
    Ok(true)
}

/// The notice names no one and quotes nothing: it may also go out by e-mail.
async fn notify_inbox(firm_id: i64, thread_id: i64) -> laravel::Result<()> {
    let recipients = events::active_users_with_permission(firm_id, MANAGE_WHATSAPP_PERMISSION).await?;
    notifications::notify_users(
        &recipients,
        &NotifyPayload {
            firm_id,
            legal_case_id: None,
            category: NotificationCategory::InboxMessage,
            kind: "whatsapp_waiting".to_string(),
            title: "WhatsApp aguarda resposta".to_string(),
            body: "Uma conversa do WhatsApp aguarda uma pessoa da equipe.".to_string(),
            link_url: Some(format!("/erp/crm/whatsapp/{thread_id}")),
            dedupe_key: None,
        },
    )
    .await?;
    Ok(())
}

/// Takes the fixed answer of the current window; `false` when the window already has one.
pub(crate) async fn claim_window_answer(firm_id: i64, thread_id: i64, now: Timestamp) -> laravel::Result<bool> {
    let claimed = laravel::db::query!(
        "UPDATE whatsapp_threads
         SET auto_reply_sent_at = {now}
         WHERE firm_id = {firm_id} AND id = {thread_id} AND auto_reply_sent_at IS NULL
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    Ok(claimed.is_some())
}

/// Gives the answer of the window back: the send failed, or a new window began.
pub(crate) async fn release_window_answer(firm_id: i64, thread_id: i64) -> laravel::Result<()> {
    laravel::db::query!(
        "UPDATE whatsapp_threads SET auto_reply_sent_at = NULL WHERE firm_id = {firm_id} AND id = {thread_id}"
    )
    .statement()
    .await?;
    Ok(())
}
