use laravel::crypt;
use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil;
use serde_json::json;

use super::disposal::disposal_blocker_in;
use crate::models::{DISPOSE_PERMISSION, STATE_DESCARTADO, VaultDocument, record_activity};
use crate::services::crm_funnel::field_error;
use crate::services::retention::{self, with_erasure};
use crate::services::vault;
use crate::support::lenient_encrypted::LenientEncrypted;

const UNREADABLE_REASON: &str =
    "O motivo deste pedido está ilegível, e o termo de eliminação não pode ser escrito. Recuse o pedido e abra outro.";

#[derive(FromRow)]
struct LockedReq {
    requested_by_id: Option<i64>,
    reason_encrypted: LenientEncrypted<String>,
    status: String,
    revision: i64,
}

#[derive(FromRow)]
struct LockedStatus {
    status: String,
    revision: i64,
}

pub async fn approve_disposal(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    decision_note: Option<&str>,
) -> laravel::Result<i64> {
    let today = retention::today()?;
    let note_enc = encrypt_decision_note(decision_note)?;

    let (term_id, objects_to_delete) = Box::pin(with_erasure(async || {
        db::transaction(async |tx| {
            approve_in_tx(
                tx,
                firm_id,
                request_id,
                actor_user_id,
                expected_revision,
                note_enc,
                today,
            )
            .await
        })
        .await
    }))
    .await?;

    for (disk_name, path) in objects_to_delete {
        if let Ok(disk) = laravel::storage::disk(&disk_name) {
            let _ = disk.delete(&path).await;
        }
    }

    Ok(term_id)
}

async fn approve_in_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    note_enc: Option<String>,
    today: civil::Date,
) -> laravel::Result<(i64, Vec<(String, String)>)> {
    let req = load_locked_request(tx, firm_id, request_id).await?;
    ensure_pending(&req.status, req.revision, expected_revision)?;
    ensure_not_requester(firm_id, request_id, actor_user_id, req.requested_by_id).await?;
    let (term_items, locked_docs) = lock_documents_for_disposal(tx, firm_id, request_id, today).await?;
    mark_request_approved(tx, firm_id, request_id, actor_user_id, note_enc).await?;
    let term_id = insert_disposal_term(tx, firm_id, request_id, &req, actor_user_id, term_items).await?;
    let objects = erase_disposed_documents(tx, firm_id, actor_user_id, term_id, locked_docs).await?;
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "vault_document.disposal_approved",
        Some("VaultDisposalTerm"),
        Some(term_id),
        json!({ "request_id": request_id }),
    )
    .await?;
    Ok((term_id, objects))
}

async fn load_locked_request(tx: &mut Transaction<'_>, firm_id: i64, request_id: i64) -> laravel::Result<LockedReq> {
    let Some(req) = tx
        .query(
            "SELECT requested_by_id, reason_encrypted, status, revision
             FROM vault_disposal_requests
             WHERE firm_id = $1 AND id = $2
             FOR UPDATE",
        )
        .bind(firm_id)
        .bind(request_id)
        .select_one_as::<LockedReq>()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    Ok(req)
}

/// Fails when the request changed since the reviewer loaded it, or was already decided.
fn ensure_pending(status: &str, revision: i64, expected_revision: i64) -> laravel::Result<()> {
    if revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "Esta solicitação foi atualizada em outra aba. Recarregue a página antes de decidir.",
        ));
    }
    if status != "pending" {
        return Err(laravel::abort_with(
            409,
            "Esta solicitação de eliminação já foi decidida.",
        ));
    }
    Ok(())
}

/// Segregation of duties: whoever requested the disposal may not approve it.
async fn ensure_not_requester(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    requested_by_id: Option<i64>,
) -> laravel::Result<()> {
    if requested_by_id != Some(actor_user_id) {
        return Ok(());
    }
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "sod.refused",
        Some("VaultDisposalRequest"),
        Some(request_id),
        json!({ "rule": "document_disposal_two_person" }),
    )
    .await?;
    Err(field_error(
        "sod",
        "Segregação de funções: quem solicitou a eliminação não pode aprová-la.",
    ))
}

/// Locks every document on the request and rejects any that is gone, already disposed or blocked.
/// Returns the disposal-term items and the locked documents, in document-id order.
async fn lock_documents_for_disposal(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    request_id: i64,
    today: civil::Date,
) -> laravel::Result<(Vec<serde_json::Value>, Vec<VaultDocument>)> {
    let doc_ids = tx
        .query(
            "SELECT document_id FROM vault_disposal_request_items
             WHERE firm_id = $1 AND disposal_request_id = $2
             ORDER BY document_id ASC",
        )
        .bind(firm_id)
        .bind(request_id)
        .select_as::<i64>()
        .await?;

    let mut term_items = Vec::with_capacity(doc_ids.len());
    let mut locked_docs = Vec::with_capacity(doc_ids.len());
    for doc_id in doc_ids {
        let doc = lock_document(tx, firm_id, doc_id).await?;
        if doc.lifecycle_state == STATE_DESCARTADO {
            return Err(field_error("disposal", "Um dos documentos já está descartado."));
        }
        if let Some(blocker) = disposal_blocker_in(tx, firm_id, &doc, today).await? {
            return Err(field_error("disposal", &blocker));
        }
        term_items.push(json!({
            "document_id": doc.id,
            "sha256": doc.sha256,
            "kind": doc.kind,
        }));
        locked_docs.push(doc);
    }
    Ok((term_items, locked_docs))
}

async fn lock_document(tx: &mut Transaction<'_>, firm_id: i64, doc_id: i64) -> laravel::Result<VaultDocument> {
    let Some(doc) = tx
        .query(
            "SELECT * FROM vault_documents
             WHERE firm_id = $1 AND id = $2 AND erased_at IS NULL
             FOR UPDATE",
        )
        .bind(firm_id)
        .bind(doc_id)
        .select_one_as::<VaultDocument>()
        .await?
    else {
        return Err(field_error("disposal", "Um dos documentos já foi eliminado."));
    };
    Ok(doc)
}

async fn mark_request_approved(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    note_enc: Option<String>,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE vault_disposal_requests
         SET status = 'approved',
             decided_by_id = $1,
             decided_at = now(),
             decision_note_encrypted = $2,
             revision = revision + 1,
             updated_at = now()
         WHERE firm_id = $3 AND id = $4",
    )
    .bind(actor_user_id)
    .bind(note_enc)
    .bind(firm_id)
    .bind(request_id)
    .update()
    .await?;
    Ok(())
}

async fn insert_disposal_term(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    request_id: i64,
    req: &LockedReq,
    actor_user_id: i64,
    term_items: Vec<serde_json::Value>,
) -> laravel::Result<i64> {
    let reason = req
        .reason_encrypted
        .read("vault_disposal_requests", request_id)
        .map_err(|_| laravel::abort_with(422, UNREADABLE_REASON))?;
    let reason_copy = crypt::encrypt_string(reason.map(String::as_str).unwrap_or_default())?;
    let items_json = serde_json::Value::Array(term_items);
    tx.query(
        "INSERT INTO vault_disposal_terms (
            firm_id, disposal_request_id, requested_by_id, approved_by_id,
            reason_encrypted, items_json
         )
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id",
    )
    .bind(firm_id)
    .bind(request_id)
    .bind(req.requested_by_id)
    .bind(actor_user_id)
    .bind(reason_copy)
    .bind(items_json)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

/// Logs the disposal, detaches references and erases every locked document.
/// Returns the storage objects to delete once the transaction commits.
async fn erase_disposed_documents(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_user_id: i64,
    term_id: i64,
    locked_docs: Vec<VaultDocument>,
) -> laravel::Result<Vec<(String, String)>> {
    let mut objects = Vec::new();
    let log_reason = crypt::encrypt_string(&format!("Termo de eliminação #{term_id}"))?;
    for doc in locked_docs {
        log_disposal(tx, firm_id, actor_user_id, &doc, &log_reason).await?;
        delete_document_chunks(tx, firm_id, doc.id).await?;
        detach_document_references(tx, firm_id, doc.id).await?;
        if let Some(proof_id) = doc.source_filing_proof_id {
            erase_filing_proof(tx, firm_id, proof_id).await?;
        }

        // Boxed: the erasure future (now including the signature link scrub, #67) would otherwise overflow the stack.
        let doc_paths = Box::pin(vault::erase_document_and_versions_in(tx, firm_id, doc.id)).await?;
        objects.extend(doc_paths);
    }
    Ok(objects)
}

async fn log_disposal(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_user_id: i64,
    doc: &VaultDocument,
    log_reason: &str,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO vault_document_lifecycle_logs (
            firm_id, document_id, user_id, from_state, to_state, reason_encrypted
         )
         VALUES ($1, $2, $3, $4, 'descartado', $5)",
    )
    .bind(firm_id)
    .bind(doc.id)
    .bind(actor_user_id)
    .bind(&doc.lifecycle_state)
    .bind(log_reason)
    .insert()
    .await?;
    Ok(())
}

async fn delete_document_chunks(tx: &mut Transaction<'_>, firm_id: i64, document_id: i64) -> laravel::Result<()> {
    tx.query(
        "DELETE FROM rag_chunks
         WHERE firm_id = $1 AND source_type = 'vault_document' AND source_id = $2",
    )
    .bind(firm_id)
    .bind(document_id)
    .delete()
    .await?;
    Ok(())
}

/// Clears the document's links from requirements, LGPD records and DSR exports.
async fn detach_document_references(tx: &mut Transaction<'_>, firm_id: i64, document_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE document_requirements
         SET vault_document_id = NULL, updated_at = now()
         WHERE firm_id = $1 AND vault_document_id = $2",
    )
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;

    tx.query(
        "UPDATE lgpd_governance_records
         SET ripd_vault_document_id = NULL, updated_at = now()
         WHERE firm_id = $1 AND ripd_vault_document_id = $2",
    )
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;

    tx.query(
        "UPDATE data_subject_requests
         SET export_vault_document_id = NULL, updated_at = now()
         WHERE firm_id = $1 AND export_vault_document_id = $2",
    )
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;
    Ok(())
}

async fn erase_filing_proof(tx: &mut Transaction<'_>, firm_id: i64, proof_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE filing_proofs
         SET erased_at = now(),
             protocol_number = '',
             return_reason = NULL,
             disk = 'vault',
             storage_path = 'erased/proofs/' || firm_id::text || '/' || id::text,
             size = 1,
             mime = 'application/pdf',
             sha256 = 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
             is_encrypted = FALSE,
             source_cleanup_pending = FALSE,
             source_cleanup_disk = NULL,
             source_cleanup_path = NULL,
             updated_at = now()
         WHERE firm_id = $1 AND id = $2 AND erased_at IS NULL",
    )
    .bind(firm_id)
    .bind(proof_id)
    .update()
    .await?;
    Ok(())
}

/// Encrypts a non-blank decision note; blank or missing notes are stored as NULL.
fn encrypt_decision_note(decision_note: Option<&str>) -> laravel::Result<Option<String>> {
    match decision_note.map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => Ok(Some(crypt::encrypt_string(n)?)),
        None => Ok(None),
    }
}

pub async fn reject_disposal(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    decision_note: Option<&str>,
) -> laravel::Result<()> {
    let note_enc = encrypt_decision_note(decision_note)?;
    db::transaction(async |tx| reject_in_tx(tx, firm_id, request_id, actor_user_id, expected_revision, note_enc).await)
        .await
}

async fn reject_in_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    note_enc: Option<String>,
) -> laravel::Result<()> {
    let Some(req) = tx
        .query("SELECT status, revision FROM vault_disposal_requests WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(request_id)
        .select_one_as::<LockedStatus>()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    ensure_pending(&req.status, req.revision, expected_revision)?;
    mark_request_rejected(tx, firm_id, request_id, actor_user_id, note_enc).await?;
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "vault_document.disposal_rejected",
        Some("VaultDisposalRequest"),
        Some(request_id),
        json!({ "permission": DISPOSE_PERMISSION }),
    )
    .await?;
    Ok(())
}

async fn mark_request_rejected(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    note_enc: Option<String>,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE vault_disposal_requests
         SET status = 'rejected',
             decided_by_id = $1,
             decided_at = now(),
             decision_note_encrypted = $2,
             revision = revision + 1,
             updated_at = now()
         WHERE firm_id = $3 AND id = $4",
    )
    .bind(actor_user_id)
    .bind(note_enc)
    .bind(firm_id)
    .bind(request_id)
    .update()
    .await?;
    Ok(())
}
