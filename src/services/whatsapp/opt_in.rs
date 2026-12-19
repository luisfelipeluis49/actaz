use laravel::model::update;
use serde_json::json;

use crate::models::{WhatsappThread, record_activity};
use crate::services::channel_capture;

/// Records explicit WhatsApp opt-in on a firm-scoped thread, syncing `contact_consents` when linked.
/// Rejects if the thread or linked contact is opted out unless `allow_regrant` is true with non-empty `evidence`.
pub async fn record_thread_opt_in(
    firm_id: i64,
    thread_id: i64,
    actor_user_id: i64,
    evidence: Option<&str>,
    allow_regrant: bool,
) -> laravel::Result<WhatsappThread> {
    let mut thread = find_firm_thread(firm_id, thread_id).await?;
    let has_evidence = evidence.map(str::trim).is_some_and(|s| !s.is_empty());
    let was_opted_out = is_thread_or_contact_opted_out(firm_id, &thread).await?;
    ensure_regrant_authorized(was_opted_out, allow_regrant, has_evidence)?;

    let now = laravel::now().timestamp();
    let next_opt_out = if was_opted_out { None } else { thread.opted_out_at };
    update!(thread {
        opted_in_at: Some(now),
        opted_out_at: next_opt_out,
    })
    .await?;

    sync_contact_opt_in(firm_id, thread.contact_id, actor_user_id, was_opted_out, now).await?;
    log_opt_in_activity(firm_id, actor_user_id, &thread, was_opted_out, has_evidence).await?;
    Ok(thread)
}

async fn find_firm_thread(firm_id: i64, thread_id: i64) -> laravel::Result<WhatsappThread> {
    WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::id.eq(thread_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

fn ensure_regrant_authorized(was_opted_out: bool, allow_regrant: bool, has_evidence: bool) -> laravel::Result<()> {
    if was_opted_out && (!allow_regrant || !has_evidence) {
        return Err(laravel::abort_with(
            422,
            "Este contato solicitou opt-out no WhatsApp. Para reativar, confirme a reautorização informando a evidência do novo consentimento.",
        ));
    }
    Ok(())
}

async fn is_thread_or_contact_opted_out(firm_id: i64, thread: &WhatsappThread) -> laravel::Result<bool> {
    if thread.is_opted_out() {
        return Ok(true);
    }
    match thread.contact_id {
        Some(cid) => channel_capture::is_whatsapp_opted_out(firm_id, cid).await,
        None => Ok(false),
    }
}

async fn sync_contact_opt_in(
    firm_id: i64,
    contact_id: Option<i64>,
    actor_user_id: i64,
    was_opted_out: bool,
    now: laravel::time::Timestamp,
) -> laravel::Result<()> {
    let Some(cid) = contact_id else {
        return Ok(());
    };
    if was_opted_out {
        channel_capture::record_whatsapp_opt_in_regrant(firm_id, cid, "staff", Some(actor_user_id), now).await
    } else {
        channel_capture::mirror_whatsapp_opt_in(firm_id, cid, "staff", Some(actor_user_id)).await
    }
}

async fn log_opt_in_activity(
    firm_id: i64,
    actor_user_id: i64,
    thread: &WhatsappThread,
    regrant: bool,
    has_evidence: bool,
) -> laravel::Result<()> {
    let details = json!({
        "thread_id": thread.id,
        "contact_id": thread.contact_id,
        "regrant": regrant,
        "has_evidence": has_evidence,
    });
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "whatsapp.opt_in.recorded",
        Some("whatsapp_thread"),
        Some(thread.id),
        details,
    )
    .await?;
    Ok(())
}
