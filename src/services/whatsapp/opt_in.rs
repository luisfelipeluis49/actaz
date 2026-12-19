use laravel::db::{self, FromRow, Transaction};
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::{WhatsappThread, record_activity};
use crate::services::channel_capture;

const MAX_EVIDENCE_CHARS: usize = 500;

#[derive(FromRow)]
struct LockedThreadRow {
    id: i64,
    contact_id: Option<i64>,
    opted_in_at: Option<Timestamp>,
    opted_out_at: Option<Timestamp>,
}

impl LockedThreadRow {
    fn is_opted_out(&self) -> bool {
        match (self.opted_out_at, self.opted_in_at) {
            (Some(out_at), Some(in_at)) => out_at >= in_at,
            (Some(_), None) => true,
            (None, _) => false,
        }
    }
}

/// Records explicit WhatsApp opt-in on a firm-scoped thread inside a `FOR UPDATE` transaction.
/// Rejects if the thread or linked contact is opted out unless `allow_regrant` is true with non-empty `evidence`.
pub async fn record_thread_opt_in(
    firm_id: i64,
    thread_id: i64,
    actor_user_id: i64,
    evidence: Option<&str>,
    allow_regrant: bool,
) -> laravel::Result<WhatsappThread> {
    let clean_evidence = sanitize_evidence(evidence);
    let now = laravel::now().timestamp();
    let (contact_id, was_opted_out) = db::transaction(async |tx| {
        let locked = lock_thread_scope(tx, firm_id, thread_id).await?;
        let was_opted_out = is_opted_out_tx(tx, firm_id, &locked).await?;
        ensure_regrant_authorized(was_opted_out, allow_regrant, clean_evidence.is_some())?;
        apply_thread_opt_in_tx(tx, firm_id, &locked, was_opted_out, now).await?;
        sync_contact_opt_in_tx(tx, firm_id, locked.contact_id, actor_user_id, was_opted_out, now).await?;
        Ok((locked.contact_id, was_opted_out))
    })
    .await?;

    let thread = find_firm_thread(firm_id, thread_id).await?;
    log_opt_in_activity(
        firm_id,
        actor_user_id,
        thread.id,
        contact_id,
        was_opted_out,
        clean_evidence.as_deref(),
    )
    .await?;
    Ok(thread)
}

async fn lock_thread_scope(tx: &mut Transaction<'_>, firm_id: i64, thread_id: i64) -> laravel::Result<LockedThreadRow> {
    let contact_id = tx
        .query("SELECT contact_id FROM whatsapp_threads WHERE firm_id = $1 AND id = $2")
        .bind(firm_id)
        .bind(thread_id)
        .scalar::<Option<i64>>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if let Some(cid) = contact_id {
        lock_contact_threads(tx, firm_id, cid).await?;
    }
    let locked = lock_single_thread(tx, firm_id, thread_id).await?;
    if locked.contact_id != contact_id
        && let Some(cid) = locked.contact_id
    {
        lock_contact_threads(tx, firm_id, cid).await?;
    }
    Ok(locked)
}

async fn lock_contact_threads(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query(
        "SELECT id FROM whatsapp_threads
         WHERE firm_id = $1 AND contact_id = $2
         ORDER BY id ASC
         FOR UPDATE",
    )
    .bind(firm_id)
    .bind(contact_id)
    .select_as::<(i64,)>()
    .await?;
    Ok(())
}

async fn lock_single_thread(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    thread_id: i64,
) -> laravel::Result<LockedThreadRow> {
    tx.query(
        "SELECT id, contact_id, opted_in_at, opted_out_at
         FROM whatsapp_threads
         WHERE firm_id = $1 AND id = $2
         FOR UPDATE",
    )
    .bind(firm_id)
    .bind(thread_id)
    .select_one_as::<LockedThreadRow>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

async fn is_opted_out_tx(tx: &mut Transaction<'_>, firm_id: i64, locked: &LockedThreadRow) -> laravel::Result<bool> {
    if locked.is_opted_out() {
        return Ok(true);
    }
    match locked.contact_id {
        Some(cid) => channel_capture::is_whatsapp_opted_out_tx(tx, firm_id, cid).await,
        None => Ok(false),
    }
}

async fn apply_thread_opt_in_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    locked: &LockedThreadRow,
    was_opted_out: bool,
    now: Timestamp,
) -> laravel::Result<()> {
    if was_opted_out {
        return clear_opt_out_and_opt_in_tx(tx, firm_id, locked, now).await;
    }
    tx.query(
        "UPDATE whatsapp_threads
         SET opted_in_at = $1, updated_at = $1
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(now)
    .bind(firm_id)
    .bind(locked.id)
    .update()
    .await?;
    Ok(())
}

async fn clear_opt_out_and_opt_in_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    locked: &LockedThreadRow,
    now: Timestamp,
) -> laravel::Result<()> {
    if let Some(cid) = locked.contact_id {
        tx.query(
            "UPDATE whatsapp_threads
             SET opted_in_at = $1, opted_out_at = NULL, updated_at = $1
             WHERE firm_id = $2 AND contact_id = $3",
        )
        .bind(now)
        .bind(firm_id)
        .bind(cid)
        .update()
        .await?;
        return Ok(());
    }
    tx.query(
        "UPDATE whatsapp_threads
         SET opted_in_at = $1, opted_out_at = NULL, updated_at = $1
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(now)
    .bind(firm_id)
    .bind(locked.id)
    .update()
    .await?;
    Ok(())
}

async fn sync_contact_opt_in_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: Option<i64>,
    actor_user_id: i64,
    was_opted_out: bool,
    now: Timestamp,
) -> laravel::Result<()> {
    let Some(cid) = contact_id else {
        return Ok(());
    };
    if was_opted_out {
        channel_capture::record_whatsapp_opt_in_regrant_tx(tx, firm_id, cid, "staff", Some(actor_user_id), now).await
    } else {
        channel_capture::mirror_whatsapp_opt_in_tx(tx, firm_id, cid, "staff", Some(actor_user_id), now).await
    }
}

async fn find_firm_thread(firm_id: i64, thread_id: i64) -> laravel::Result<WhatsappThread> {
    WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::id.eq(thread_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

fn sanitize_evidence(evidence: Option<&str>) -> Option<String> {
    let trimmed = evidence?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let clean: String = trimmed
        .chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .take(MAX_EVIDENCE_CHARS)
        .collect();
    let clean = clean.trim().to_string();
    (!clean.is_empty()).then_some(clean)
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

async fn log_opt_in_activity(
    firm_id: i64,
    actor_user_id: i64,
    thread_id: i64,
    contact_id: Option<i64>,
    regrant: bool,
    evidence: Option<&str>,
) -> laravel::Result<()> {
    let mut details = json!({
        "thread_id": thread_id,
        "contact_id": contact_id,
        "regrant": regrant,
        "has_evidence": evidence.is_some(),
    });
    if let Some(ev) = evidence {
        details["evidence"] = json!(ev);
    }
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "whatsapp.opt_in.recorded",
        Some("whatsapp_thread"),
        Some(thread_id),
        details,
    )
    .await?;
    Ok(())
}
