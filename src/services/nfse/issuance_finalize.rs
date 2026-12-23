//! Revision-guarded answers to a request that created no note, and the production-only copy of a note on
//! `invoices` (B3, B4, B5, H2, H3, M1, M7) (#439, ADR 0086). A note itself is stored by `issuance_found`.
//!
//! **Lock order invariant:** see `issuance_locks`. The transactions that use these steps insert nothing that
//! references `firms`, so they start at `invoices` and then take `nfse_documents`.

use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::json;

use crate::models::record_activity;

use super::errors::PlainRejection;
use super::state_notes::{CODE_RESEND_REFUSED, RESEND_REFUSED_GUIDANCE};

pub(super) async fn lock_invoice_has_mirror_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
) -> laravel::Result<bool> {
    tx.query(
        "SELECT (nsfe_number IS NOT NULL OR nsfe_issued_on IS NOT NULL OR nsfe_xml_encrypted IS NOT NULL)
         FROM invoices WHERE firm_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(firm_id)
    .bind(invoice_id)
    .scalar::<bool>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

pub(super) async fn audit_nfse_event(firm_id: i64, actor_id: i64, doc_id: i64, action: &str, meta: serde_json::Value) {
    let _ = record_activity(
        Some(firm_id),
        Some(actor_id),
        action,
        Some("nfse_document"),
        Some(doc_id),
        meta,
    )
    .await;
}

pub(super) async fn sync_authorized_to_invoice_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    nfse_number: Option<&str>,
    issued_on: &str,
    enc_xml: &str,
) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.invoice_nsfe_write','on',true)")
        .statement()
        .await?;
    tx.query("SELECT set_config('actaz.invoice_nsfe_replace','on',true)")
        .statement()
        .await?;
    let updated = tx
        .query(
            "UPDATE invoices
             SET nsfe_number = $1, nsfe_issued_on = $2::date, nsfe_xml_encrypted = $3
             WHERE firm_id = $4 AND id = $5",
        )
        .bind(nfse_number)
        .bind(issued_on)
        .bind(enc_xml)
        .bind(firm_id)
        .bind(invoice_id)
        .update()
        .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

pub(super) async fn finalize_validated_only(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    summary: &str,
    raw_xml: &str,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(raw_xml)?;
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'validada_teste', authorized_xml_encrypted = {enc_xml},
             rejection_code = 'VALIDADA_TESTE', rejection_message = {summary},
             rejection_guidance = 'Modo de validação em teste (sem valor fiscal): nenhuma nota fiscal foi criada. A emissão de notas reais ainda não está liberada no ActaZ.',
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'enviando' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    let _ = record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.validated_only",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id }),
    )
    .await;
    Ok(())
}

pub(super) async fn finalize_rejected(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    plain: &PlainRejection,
) -> laravel::Result<()> {
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'rejeitada', rejection_code = {plain.code}, rejection_message = {plain.message},
             rejection_guidance = {plain.guidance}, last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'enviando' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    let meta = json!({ "nfse_document_id": doc_id, "code": plain.code });
    audit_nfse_event(firm_id, actor_id, doc_id, "finance.nfse.rejected", meta).await;
    Ok(())
}

/// The authority refused the second sending of a request whose first result is unknown. That says nothing
/// about the first one, so the attempt stays unsettled and keeps the reason of the refusal (#459).
pub(super) async fn store_refused_resend(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    plain: &PlainRejection,
) -> laravel::Result<()> {
    let message = format!(
        "A autoridade fiscal recusou o reenvio ({}): {}",
        plain.code, plain.message
    );
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'incerta', rejection_code = {CODE_RESEND_REFUSED}, rejection_message = {message},
             rejection_guidance = {RESEND_REFUSED_GUIDANCE},
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'enviando' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    let meta = json!({ "nfse_document_id": doc_id, "code": plain.code });
    audit_nfse_event(firm_id, actor_id, doc_id, "finance.nfse.resend_refused", meta).await;
    Ok(())
}
