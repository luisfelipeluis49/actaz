//! The one lock order of NFS-e transactions (#459, ADR 0086):
//!
//! `firms` -> `invoices` -> `firm_nfse_settings` -> `nfse_documents`
//!
//! Cancelling an invoice locks `firms` for update and then the invoice. Inserting a document or an
//! activity log entry makes Postgres take a key-share lock on `firms`, because both reference it. A
//! transaction that locked the invoice first would then wait for the cancellation, which waits for the
//! invoice. Every transaction that will insert such a row takes the key-share lock before anything else.
//!
//! `firm_certificates` comes before `nfse_documents` in the transactions that write both (key rotation, removal of a
//! member). A document names its certificate, so writing it takes a key-share lock there too, after the document's
//! own. That one never waits: no transaction locks a certificate `FOR UPDATE` or changes its key.

use laravel::db::Transaction;
use serde_json::json;

/// First lock of a transaction that will insert a row referencing `firms`. Two of them never wait for
/// each other; the exclusive lock of an invoice cancellation does.
pub(super) async fn share_firm_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id = $1 FOR KEY SHARE")
        .bind(firm_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

pub(super) async fn lock_invoice_tx(tx: &mut Transaction<'_>, firm_id: i64, invoice_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM invoices WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(invoice_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

/// Activity log entry that exists only when the change it describes was committed. Needs `share_firm_tx`.
pub(super) async fn audit_document_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    (invoice_id, doc_id): (i64, i64),
    action: &str,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO activity_log (firm_id, user_id, action, subject_type, subject_id, metadata, created_at)
         VALUES ($1, $2, $3, 'nfse_document', $4, $5, NOW())",
    )
    .bind(firm_id)
    .bind(actor_id)
    .bind(action)
    .bind(doc_id)
    .bind(json!({ "invoice_id": invoice_id, "nfse_document_id": doc_id }))
    .insert()
    .await?;
    Ok(())
}
