//! Revision-guarded state finalization for `nfse_documents` and production-only `invoices` sync
//! (B3, B4, B5, H2, H3, M1, M7) (#439, ADR 0086).
//!
//! **Lock order invariant:** every multi-table transaction touching `invoices` and `nfse_documents`
//! (claim, authorize, cancel, offline mirror repair, conflict closure, manual NFS-e, invoice cancel)
//! MUST lock `invoices` FIRST (`SELECT ... FROM invoices WHERE firm_id = $1 AND id = $2 FOR UPDATE`),
//! then `nfse_documents`. Keeping one order prevents Postgres deadlocks between concurrent paths.

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::record_activity;

use super::contract::StateText;
use super::provider::{AuthorizedNote, NfseProvider};

/// Finalizes an authorized NFS-e with strict revision check (M1), syncing `invoices.nsfe_*` ONLY in
/// `producao` (B4). Locks `invoices` before `nfse_documents`. Takes `nsfe_issued_on` directly from
/// the date written in the note's own XML (no UTC-3 shift). When the note's XML lacks a readable
/// issue date, still stores key and XML as `autorizada` and leaves the invoice mirror waiting
/// (`invoice_out_of_sync = true`) with a plain explanation (M4).
#[allow(clippy::too_many_arguments)]
pub(super) async fn finalize_authorized(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    expected_rev: i64,
    environment: &str,
    actor_id: i64,
    note: &AuthorizedNote,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(&note.xml)?;
    let issued_on = readable_issue_date(note, provider);
    if environment == "producao" && issued_on.is_none() {
        return persist_authorized_missing_date(
            firm_id,
            invoice_id,
            doc_id,
            expected_rev,
            actor_id,
            note,
            &enc_xml,
            provider.texts().missing_issue_date,
        )
        .await;
    }
    authorize_and_sync(
        firm_id,
        invoice_id,
        doc_id,
        expected_rev,
        environment,
        note,
        issued_on.as_deref(),
        &enc_xml,
    )
    .await?;
    let meta = json!({ "invoice_id": invoice_id, "nfse_document_id": doc_id, "environment": environment });
    audit_nfse_event(firm_id, actor_id, doc_id, "finance.nfse.authorized", meta).await;
    Ok(())
}

/// The date the provider already read, or else the one written in the note. Never an invented one.
fn readable_issue_date(note: &AuthorizedNote, provider: &dyn NfseProvider) -> Option<String> {
    note.issued_on_date
        .clone()
        .or_else(|| provider.issued_on_date_from_xml(&note.xml))
}

#[allow(clippy::too_many_arguments)]
async fn persist_authorized_missing_date(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    note: &AuthorizedNote,
    enc_xml: &str,
    text: StateText,
) -> laravel::Result<()> {
    let (msg, guidance) = (text.message, text.guidance);
    let access_key = note.access_key.as_deref();
    let nfse_number = note.nfse_number.as_deref();
    let issued_at = note.issued_at;
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'autorizada', access_key = {access_key},
             nfse_number = {nfse_number}, issued_at = {issued_at},
             authorized_xml_encrypted = {enc_xml},
             rejection_code = 'DATA_EMISSAO_AUSENTE', rejection_message = {msg}, rejection_guidance = {guidance},
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status IN ('enviando', 'incerta') AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    let meta = json!({ "invoice_id": invoice_id, "nfse_document_id": doc_id, "environment": "producao", "missing_issue_date": true });
    audit_nfse_event(firm_id, actor_id, doc_id, "finance.nfse.authorized", meta).await;
    Ok(())
}

/// Stores the authorized note and its invoice mirror together. If that fails, the note alone is stored,
/// so an authorized answer is never lost, and the error is still reported.
#[allow(clippy::too_many_arguments)]
async fn authorize_and_sync(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    expected_rev: i64,
    environment: &str,
    note: &AuthorizedNote,
    issued_on: Option<&str>,
    enc_xml: &str,
) -> laravel::Result<()> {
    let saved = db::transaction(async |tx| {
        if environment == "producao" {
            lock_invoice_has_mirror_tx(tx, firm_id, invoice_id).await?;
        }
        mark_doc_authorized_tx(tx, firm_id, doc_id, expected_rev, note, enc_xml).await?;
        if environment == "producao"
            && let Some(date) = issued_on
        {
            let mirror_num = note.nfse_number.as_deref().or(note.access_key.as_deref());
            sync_authorized_to_invoice_tx(tx, firm_id, invoice_id, mirror_num, date, enc_xml).await?;
        }
        Ok(())
    })
    .await;
    if saved.is_err() {
        fallback_persist_with_log(firm_id, invoice_id, doc_id, expected_rev, note, enc_xml).await;
    }
    saved
}

async fn fallback_persist_with_log(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    expected_rev: i64,
    note: &AuthorizedNote,
    enc_xml: &str,
) {
    if let Err(fb_err) = persist_authorized_doc_fallback(firm_id, doc_id, expected_rev, note, enc_xml).await {
        tracing::error!(
            firm_id,
            invoice_id,
            doc_id,
            "CRITICAL: failed to persist authorized NFS-e fallback after finalize error: {fb_err}"
        );
    }
}

type StoredMirrorRow = (Option<String>, Option<String>, Option<Encrypted<String>>, String);

/// Repairs a `producao` `autorizada` note whose `invoices.nsfe_*` mirror is empty from the stored
/// encrypted XML, with ZERO network calls. Locks `invoices` first, then `nfse_documents`.
pub(super) async fn repair_invoice_mirror(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| repair_invoice_mirror_tx(tx, firm_id, invoice_id, doc_id).await).await?;
    let meta = json!({ "invoice_id": invoice_id, "nfse_document_id": doc_id });
    audit_nfse_event(firm_id, actor_id, doc_id, "finance.nfse.mirror_repaired", meta).await;
    Ok(())
}

async fn repair_invoice_mirror_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
) -> laravel::Result<()> {
    if lock_invoice_has_mirror_tx(tx, firm_id, invoice_id).await? {
        return Ok(());
    }
    let row = tx
        .query(
            "SELECT nfse_number, access_key, authorized_xml_encrypted, provider
             FROM nfse_documents
             WHERE firm_id = $1 AND id = $2 AND invoice_id = $3
               AND environment = 'producao' AND status = 'autorizada' FOR UPDATE",
        )
        .bind(firm_id)
        .bind(doc_id)
        .bind(invoice_id)
        .select_one_as::<StoredMirrorRow>()
        .await?
        .ok_or_else(|| laravel::abort(409))?;
    let xml = row
        .2
        .as_ref()
        .ok_or_else(|| laravel::abort_with(500, "NFS-e autorizada sem XML armazenado."))?;
    let provider = super::resolve_provider_by_code(firm_id, &row.3)
        .ok_or_else(|| invalid("nfse", "O provedor original desta NFS-e não está disponível."))?;
    let issued_on = provider
        .issued_on_date_from_xml(xml.as_str())
        .ok_or_else(|| invalid("nfse", provider.texts().missing_issue_date_on_repair))?;
    let enc_xml = crypt::encrypt_string(xml.as_str())?;
    let mirror_num = row.0.as_deref().or(row.1.as_deref());
    sync_authorized_to_invoice_tx(tx, firm_id, invoice_id, mirror_num, &issued_on, &enc_xml).await
}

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

async fn mark_doc_authorized_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    note: &AuthorizedNote,
    enc_xml: &str,
) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE nfse_documents
             SET status = 'autorizada', access_key = $1, nfse_number = $2, issued_at = $3,
                 authorized_xml_encrypted = $4, rejection_code = NULL, rejection_message = NULL,
                 rejection_guidance = NULL, last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
             WHERE firm_id = $5 AND id = $6 AND status IN ('enviando', 'incerta') AND revision = $7",
        )
        .bind(note.access_key.as_deref())
        .bind(note.nfse_number.as_deref())
        .bind(note.issued_at)
        .bind(enc_xml)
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

async fn persist_authorized_doc_fallback(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    note: &AuthorizedNote,
    enc_xml: &str,
) -> laravel::Result<()> {
    db::transaction(async |tx| mark_doc_authorized_tx(tx, firm_id, doc_id, expected_rev, note, enc_xml).await).await
}

async fn sync_authorized_to_invoice_tx(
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
             rejection_guidance = 'Modo de validação em teste (sem valor fiscal): nenhuma nota fiscal foi criada. Para emitir uma nota real, ative o ambiente de Produção após conferência.',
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
    code: &str,
    raw_message: &str,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let plain = provider.explain_rejection(code, raw_message);
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'rejeitada', rejection_code = {plain.code}, rejection_message = {plain.message},
             rejection_guidance = {plain.guidance}, last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status IN ('enviando', 'incerta') AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    let _ = record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.rejected",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id, "code": plain.code }),
    )
    .await;
    Ok(())
}
