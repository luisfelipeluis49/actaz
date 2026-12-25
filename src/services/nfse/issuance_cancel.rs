//! Cancellation state transitions (`autorizada -> cancelando -> cancelada` / revert on refusal)
//! with `invoices`-first lock ordering (#1, #3, B3, H2, M1) (#439, ADR 0086).

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};
use laravel::time::Timestamp;
use serde_json::json;

use super::contract::StateText;
use super::errors::PlainRejection;
use super::issuance_finalize::{audit_nfse_event, lock_invoice_has_mirror_tx};
use super::issuance_queries::STALE_INFLIGHT_SECS;
use super::state_notes::{CODE_REPLACED, REFUSAL_UNCONFIRMED_GUIDANCE, REPLACED_GUIDANCE};

/// Atomically moves `autorizada -> cancelando` before calling the tax authority (H2, M1).
pub(super) async fn begin_cancellation(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    reason_code: &str,
    reason_text: &str,
) -> laravel::Result<i64> {
    let enc_reason = crypt::encrypt_string(reason_text)?;
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'cancelando', cancellation_reason_code = {reason_code},
             cancellation_reason_encrypted = {enc_reason},
             rejection_code = NULL, rejection_message = NULL, rejection_guidance = NULL,
             last_request_at = NOW(), last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'autorizada' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(expected_rev + 1)
}

/// Atomically claims a stale `cancelando` (> `STALE_INFLIGHT_SECS`) row for a safe retry after
/// event query returned `NotFound`, bumping `revision` and `last_request_at` to prevent concurrent resends (M1).
pub(super) async fn claim_stale_cancellation_retry(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    reason_code: &str,
    reason_text: &str,
) -> laravel::Result<i64> {
    let enc_reason = crypt::encrypt_string(reason_text)?;
    let updated = db::query!(
        "UPDATE nfse_documents
         SET cancellation_reason_code = {reason_code},
             cancellation_reason_encrypted = {enc_reason},
             rejection_code = NULL, rejection_message = NULL, rejection_guidance = NULL,
             last_request_at = NOW(), last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'cancelando' AND revision = {expected_rev}
           AND COALESCE(last_request_at, updated_at) < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(expected_rev + 1)
}

/// Reverts `cancelando -> autorizada` ONLY on an explicit refusal returned by the tax authority (#3).
pub(super) async fn revert_cancellation_to_authorized(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
) -> laravel::Result<()> {
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'autorizada', cancellation_reason_code = NULL,
             cancellation_reason_encrypted = NULL,
             rejection_code = NULL, rejection_message = NULL, rejection_guidance = NULL,
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'cancelando' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

/// Says on a `cancelando` document why it is still pending: not found, no reply, or a failed lookup. None of
/// them proves that the cancellation failed; only an explicit refusal reverts to `autorizada` (#3).
pub(super) async fn note_pending_cancellation(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    code: &str,
    text: StateText,
) -> laravel::Result<()> {
    let (msg, guidance) = (text.message, text.guidance);
    let updated = db::query!(
        "UPDATE nfse_documents
         SET rejection_code = {code}, rejection_message = {msg}, rejection_guidance = {guidance},
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'cancelando' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

/// The authority refused the request and the lookup that should confirm it had no answer: the document
/// stays `cancelando` and keeps the reason of the refusal (#459).
pub(super) async fn store_unconfirmed_refusal(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    refusal: &PlainRejection,
) -> laravel::Result<()> {
    let message = format!("A autoridade fiscal recusou o cancelamento: {}", refusal.message);
    let guidance = format!("{} {REFUSAL_UNCONFIRMED_GUIDANCE}", refusal.guidance);
    let updated = db::query!(
        "UPDATE nfse_documents
         SET rejection_code = {refusal.code}, rejection_message = {message}, rejection_guidance = {guidance},
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'cancelando' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

/// What a pending cancellation says about the request that was sent, which claiming a retry clears.
#[derive(db::FromRow)]
pub(super) struct EarlierRequest {
    last_request_at: Option<Timestamp>,
    cancellation_reason_code: Option<String>,
    cancellation_reason_encrypted: Option<Encrypted<String>>,
    rejection_code: Option<String>,
    rejection_message: Option<String>,
    rejection_guidance: Option<String>,
}

pub(super) async fn earlier_request(firm_id: i64, doc_id: i64, expected_rev: i64) -> laravel::Result<EarlierRequest> {
    db::query!(
        "SELECT last_request_at, cancellation_reason_code, cancellation_reason_encrypted,
                rejection_code, rejection_message, rejection_guidance
         FROM nfse_documents
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'cancelando' AND revision = {expected_rev}"
    )
    .select_one_as::<EarlierRequest>()
    .await?
    .ok_or_else(|| laravel::abort(409))
}

/// A retry that could not be prepared sent nothing. The document tells the story of the earlier request again: its
/// reason, why the authority refused it, and the time from which the wait counts.
pub(super) async fn restore_earlier_request(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    earlier: &EarlierRequest,
) -> laravel::Result<()> {
    let reason = earlier.cancellation_reason_encrypted.as_ref();
    let enc_reason = reason.map(|text| crypt::encrypt_string(text.as_str())).transpose()?;
    let updated = db::query!(
        "UPDATE nfse_documents
         SET last_request_at = {earlier.last_request_at}, cancellation_reason_code = {earlier.cancellation_reason_code},
             cancellation_reason_encrypted = {enc_reason}, rejection_code = {earlier.rejection_code},
             rejection_message = {earlier.rejection_message}, rejection_guidance = {earlier.rejection_guidance},
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'cancelando' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

/// What proves that the note ended.
pub(super) struct EndedNote {
    pub event_xml: String,
    /// Set when another note took its place: what the page says about the substitute.
    pub replaced: Option<String>,
}

/// Marks `cancelando -> cancelada` and clears the `invoices.nsfe_*` mirror in `producao` when
/// non-empty (B3, H2, M1). Locks `invoices` FIRST, then `nfse_documents` (#1).
#[allow(clippy::too_many_arguments)]
pub(super) async fn mark_cancelled(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    expected_rev: i64,
    environment: &str,
    actor_id: i64,
    ended: &EndedNote,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(&ended.event_xml)?;
    db::transaction(async |tx| {
        let has_mirror = if environment == "producao" {
            lock_invoice_has_mirror_tx(tx, firm_id, invoice_id).await?
        } else {
            false
        };
        update_doc_cancelled_tx(
            tx,
            firm_id,
            doc_id,
            expected_rev,
            actor_id,
            &enc_xml,
            ended.replaced.as_deref(),
        )
        .await?;
        if has_mirror {
            clear_invoice_nsfe_mirror_tx(tx, firm_id, invoice_id).await?;
        }
        Ok(())
    })
    .await?;
    let meta = json!({ "nfse_document_id": doc_id });
    audit_nfse_event(firm_id, actor_id, doc_id, "finance.nfse.cancelled", meta).await;
    Ok(())
}

async fn update_doc_cancelled_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    enc_xml: &str,
    replaced: Option<&str>,
) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE nfse_documents
             SET status = 'cancelada', cancellation_xml_encrypted = $1,
                 rejection_code = $6, rejection_message = $7, rejection_guidance = $8,
                 cancelled_at = NOW(), cancelled_by_user_id = $2,
                 last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
             WHERE firm_id = $3 AND id = $4 AND status = 'cancelando' AND revision = $5",
        )
        .bind(enc_xml)
        .bind(actor_id)
        .bind(firm_id)
        .bind(doc_id)
        .bind(expected_rev)
        .bind(replaced.map(|_| CODE_REPLACED))
        .bind(replaced)
        .bind(replaced.map(|_| REPLACED_GUIDANCE))
        .update()
        .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

async fn clear_invoice_nsfe_mirror_tx(tx: &mut Transaction<'_>, firm_id: i64, invoice_id: i64) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.invoice_nsfe_replace','on',true)")
        .statement()
        .await?;
    tx.query(
        "UPDATE invoices
         SET nsfe_number = NULL, nsfe_issued_on = NULL, nsfe_xml_encrypted = NULL
         WHERE firm_id = $1 AND id = $2
           AND (nsfe_number IS NOT NULL OR nsfe_issued_on IS NOT NULL OR nsfe_xml_encrypted IS NOT NULL)",
    )
    .bind(firm_id)
    .bind(invoice_id)
    .update()
    .await?;
    Ok(())
}
