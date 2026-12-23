//! Cancellation state transitions (`autorizada -> cancelando -> cancelada` / revert on refusal)
//! with `invoices`-first lock ordering (#1, #3, B3, H2, M1) (#439, ADR 0086).

use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::json;

use super::issuance_finalize::{audit_nfse_event, lock_invoice_has_mirror_tx};
use super::issuance_queries::STALE_INFLIGHT_SECS;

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
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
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
/// event query returned `NotFound`, bumping `revision` and `updated_at` to prevent concurrent resends (M1).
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
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'cancelando' AND revision = {expected_rev}
           AND updated_at < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)"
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

/// Keeps a `cancelando` document in `cancelando` when an event query returns 404 (a 404 never proves
/// cancellation failed; only an explicit refusal by the authority reverts to `autorizada`, #3).
pub(super) async fn keep_cancelling_after_not_found(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
) -> laravel::Result<()> {
    let msg = "O evento de cancelamento ainda não foi localizado na autoridade fiscal (404), o que não comprova que o cancelamento tenha falhado.";
    let guidance = "Aguarde a janela de espera e consulte novamente ou verifique o portal da NFS-e. A nota permanece em 'cancelando' até confirmação ou recusa explícita.";
    let updated = db::query!(
        "UPDATE nfse_documents
         SET rejection_code = 'CANCELAMENTO_NAO_LOCALIZADO',
             rejection_message = {msg}, rejection_guidance = {guidance},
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
    event_xml: &str,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(event_xml)?;
    db::transaction(async |tx| {
        let has_mirror = if environment == "producao" {
            lock_invoice_has_mirror_tx(tx, firm_id, invoice_id).await?
        } else {
            false
        };
        update_doc_cancelled_tx(tx, firm_id, doc_id, expected_rev, actor_id, &enc_xml).await?;
        if has_mirror {
            clear_invoice_nsfe_mirror_tx(tx, firm_id, invoice_id).await?;
        }
        Ok(())
    })
    .await?;
    audit_nfse_event(
        firm_id,
        actor_id,
        doc_id,
        "finance.nfse.cancelled",
        json!({ "nfse_document_id": doc_id }),
    )
    .await;
    Ok(())
}

async fn update_doc_cancelled_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    enc_xml: &str,
) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE nfse_documents
             SET status = 'cancelada', cancellation_xml_encrypted = $1,
                 rejection_code = NULL, rejection_message = NULL, rejection_guidance = NULL,
                 cancelled_at = NOW(), cancelled_by_user_id = $2,
                 last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
             WHERE firm_id = $3 AND id = $4 AND status = 'cancelando' AND revision = $5",
        )
        .bind(enc_xml)
        .bind(actor_id)
        .bind(firm_id)
        .bind(doc_id)
        .bind(expected_rev)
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
