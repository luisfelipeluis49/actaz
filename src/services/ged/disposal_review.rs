use laravel::crypt::{self, Encrypted};
use laravel::db::{self, FromRow};
use serde_json::json;

use super::disposal::disposal_blocker_in;
use crate::models::{DISPOSE_PERMISSION, STATE_DESCARTADO, VaultDocument, record_activity};
use crate::services::crm_funnel::field_error;
use crate::services::retention::{self, with_erasure};
use crate::services::vault;

pub async fn approve_disposal(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    decision_note: Option<&str>,
) -> laravel::Result<i64> {
    let today = retention::today()?;
    let note_enc = match decision_note.map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => Some(crypt::encrypt_string(n)?),
        None => None,
    };

    let (term_id, objects_to_delete) = Box::pin(with_erasure(async || {
        db::transaction(async |tx| {
            #[derive(FromRow)]
            struct LockedReq {
                requested_by_id: Option<i64>,
                reason_encrypted: Encrypted<String>,
                status: String,
                revision: i64,
            }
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

            if req.revision != expected_revision {
                return Err(laravel::abort_with(
                    409,
                    "Esta solicitação foi atualizada em outra aba. Recarregue a página antes de decidir.",
                ));
            }
            if req.status != "pending" {
                return Err(laravel::abort_with(
                    409,
                    "Esta solicitação de eliminação já foi decidida.",
                ));
            }

            if req.requested_by_id == Some(actor_user_id) {
                record_activity(
                    Some(firm_id),
                    Some(actor_user_id),
                    "sod.refused",
                    Some("VaultDisposalRequest"),
                    Some(request_id),
                    json!({ "rule": "document_disposal_two_person" }),
                )
                .await?;
                return Err(field_error(
                    "sod",
                    "Segregação de funções: quem solicitou a eliminação não pode aprová-la.",
                ));
            }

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

            let reason_copy = crypt::encrypt_string(req.reason_encrypted.as_str())?;
            let items_json = serde_json::Value::Array(term_items);
            let term_id = tx
                .query(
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
                .ok_or_else(|| laravel::abort(500))?;

            let mut objects = Vec::new();
            let log_reason = crypt::encrypt_string(&format!("Termo de eliminação #{term_id}"))?;
            for doc in locked_docs {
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
                .bind(&log_reason)
                .insert()
                .await?;

                tx.query(
                    "DELETE FROM rag_chunks
                     WHERE firm_id = $1 AND source_type = 'vault_document' AND source_id = $2",
                )
                .bind(firm_id)
                .bind(doc.id)
                .delete()
                .await?;

                tx.query(
                    "UPDATE document_requirements
                     SET vault_document_id = NULL, updated_at = now()
                     WHERE firm_id = $1 AND vault_document_id = $2",
                )
                .bind(firm_id)
                .bind(doc.id)
                .update()
                .await?;

                tx.query(
                    "UPDATE lgpd_governance_records
                     SET ripd_vault_document_id = NULL, updated_at = now()
                     WHERE firm_id = $1 AND ripd_vault_document_id = $2",
                )
                .bind(firm_id)
                .bind(doc.id)
                .update()
                .await?;

                tx.query(
                    "UPDATE data_subject_requests
                     SET export_vault_document_id = NULL, updated_at = now()
                     WHERE firm_id = $1 AND export_vault_document_id = $2",
                )
                .bind(firm_id)
                .bind(doc.id)
                .update()
                .await?;

                if let Some(proof_id) = doc.source_filing_proof_id {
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
                }

                // Boxed: the erasure future (now including the signature link scrub, #67) would otherwise overflow the stack.
                let doc_paths = Box::pin(vault::erase_document_and_versions_in(tx, firm_id, doc.id)).await?;
                objects.extend(doc_paths);
            }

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

pub async fn reject_disposal(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    decision_note: Option<&str>,
) -> laravel::Result<()> {
    let note_enc = match decision_note.map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => Some(crypt::encrypt_string(n)?),
        None => None,
    };
    db::transaction(async |tx| {
        #[derive(FromRow)]
        struct LockedReq {
            status: String,
            revision: i64,
        }
        let Some(req) = tx
            .query("SELECT status, revision FROM vault_disposal_requests WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(request_id)
            .select_one_as::<LockedReq>()
            .await?
        else {
            return Err(laravel::abort(404));
        };
        if req.revision != expected_revision {
            return Err(laravel::abort_with(
                409,
                "Esta solicitação foi atualizada em outra aba. Recarregue a página antes de decidir.",
            ));
        }
        if req.status != "pending" {
            return Err(laravel::abort_with(
                409,
                "Esta solicitação de eliminação já foi decidida.",
            ));
        }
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
    })
    .await
}
