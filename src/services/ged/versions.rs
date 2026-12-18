use laravel::crypt;
use laravel::db::{self, FromRow, Transaction};
use serde_json::json;

use crate::models::{
    STATE_APROVADO, STATE_ARQUIVADO, STATE_ASSINADO, STATE_DESCARTADO, STATE_EM_ASSINATURA, STATE_EM_REVISAO,
    STATE_RASCUNHO, STATE_RETENCAO, STATE_SOLICITADO, VaultDocument, VaultDocumentVersion, record_activity,
};
use crate::services::crm_funnel::field_error;
use crate::services::vault;

async fn check_and_resolve_version_state_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    current_state: &str,
    doc_requires_review: bool,
    field: &str,
) -> laravel::Result<(&'static str, bool)> {
    match current_state {
        STATE_SOLICITADO => Ok((STATE_SOLICITADO, false)),
        STATE_RASCUNHO => Ok((STATE_RASCUNHO, false)),
        STATE_EM_REVISAO => Ok((STATE_EM_REVISAO, false)),
        STATE_ARQUIVADO => {
            let firm_requires_review = tx
                .query("SELECT require_document_review FROM firm_security_policies WHERE firm_id = $1")
                .bind(firm_id)
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
            let effective_review = doc_requires_review || firm_requires_review;
            let (next_state, log_reason, clear_retention) = if effective_review {
                (
                    STATE_RASCUNHO,
                    "Nova versão enviada; documento reaberto para revisão.",
                    true,
                )
            } else {
                (STATE_ARQUIVADO, "Nova versão enviada.", false)
            };
            let reason_enc = crypt::encrypt_string(log_reason)?;
            tx.query(
                "INSERT INTO vault_document_lifecycle_logs (
                    firm_id, document_id, user_id, from_state, to_state, reason_encrypted
                 )
                 VALUES ($1, $2, $3, 'arquivado', $4, $5)",
            )
            .bind(firm_id)
            .bind(document_id)
            .bind(actor_user_id)
            .bind(next_state)
            .bind(reason_enc)
            .insert()
            .await?;
            Ok((next_state, clear_retention))
        }
        STATE_APROVADO | STATE_EM_ASSINATURA | STATE_ASSINADO | STATE_RETENCAO | STATE_DESCARTADO => Err(field_error(
            field,
            "Não é possível enviar ou restaurar versão neste estado. Reabra o documento para rascunho por meio de uma transição registrada.",
        )),
        _ => Err(field_error(
            field,
            "Não é possível enviar ou restaurar versão neste estado.",
        )),
    }
}

pub async fn upload_new_version(
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    bytes: Vec<u8>,
    change_note: Option<&str>,
) -> laravel::Result<VaultDocumentVersion> {
    let Some(mime_type) = vault::sniff_mime(&bytes) else {
        return Err(field_error("file", "Envie um arquivo PDF, JPEG ou PNG válido."));
    };
    let prepared = vault::prepare_version_bytes(firm_id, document_id, mime_type, bytes).await?;
    let note_encrypted = match change_note.map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => Some(crypt::encrypt_string(n)?),
        None => None,
    };

    let result = Box::pin(db::transaction(async |tx| {
        #[derive(FromRow)]
        struct LockedDoc {
            revision: i64,
            current_version_number: i32,
            lifecycle_state: String,
            requires_review: bool,
            confidentiality_level: String,
            title_encrypted: String,
            data_key_encrypted: String,
        }
        let Some(doc) = tx
            .query(
                "SELECT revision, current_version_number, lifecycle_state, requires_review,
                        confidentiality_level, title_encrypted, data_key_encrypted
                 FROM vault_documents
                 WHERE firm_id = $1 AND id = $2 AND deleted_at IS NULL AND erased_at IS NULL
                 FOR UPDATE",
            )
            .bind(firm_id)
            .bind(document_id)
            .select_one_as::<LockedDoc>()
            .await?
        else {
            return Err(laravel::abort(404));
        };

        crate::services::signing::ensure_no_open_request_in(tx, firm_id, document_id).await?;

        if doc.revision != expected_revision {
            return Err(laravel::abort_with(
                409,
                "Este documento foi atualizado em outra aba. Recarregue a página antes de enviar nova versão.",
            ));
        }

        let (next_state, clear_retention) = check_and_resolve_version_state_in(
            tx,
            firm_id,
            document_id,
            actor_user_id,
            &doc.lifecycle_state,
            doc.requires_review,
            "file",
        )
        .await?;

        let new_title_encrypted = vault::rewrap_title_for_new_data_key(
            firm_id,
            document_id,
            &doc.data_key_encrypted,
            &doc.title_encrypted,
            &prepared.data_key_encrypted,
        )?;

        let next_ver = doc.current_version_number + 1;
        let version_id = tx
            .query(
                "INSERT INTO vault_document_versions (
                    firm_id, document_id, version_number, disk, storage_path, data_key_encrypted,
                    mime_type, size_bytes, sha256, uploaded_by_id, change_note_encrypted
                 )
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
                 RETURNING id",
            )
            .bind(firm_id)
            .bind(document_id)
            .bind(next_ver)
            .bind(&prepared.disk)
            .bind(&prepared.storage_path)
            .bind(&prepared.data_key_encrypted)
            .bind(&prepared.mime_type)
            .bind(prepared.size_bytes)
            .bind(&prepared.sha256)
            .bind(actor_user_id)
            .bind(note_encrypted)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;

        tx.query(
            "UPDATE vault_documents
             SET title_encrypted = $1,
                 disk = $2,
                 storage_path = $3,
                 data_key_encrypted = $4,
                 mime_type = $5,
                 size_bytes = $6,
                 sha256 = $7,
                 current_version_number = $8,
                 lifecycle_state = $9::text,
                 retention_ends_on = CASE WHEN $10 THEN NULL ELSE retention_ends_on END,
                 draft_author_id = CASE WHEN $9::text = 'rascunho' THEN $11 ELSE draft_author_id END,
                 transcript_encrypted = NULL,
                 transcript_model = NULL,
                 transcribed_at = NULL,
                 last_integrity_check_at = NULL,
                 last_integrity_status = NULL,
                 revision = revision + 1,
                 updated_at = now()
             WHERE firm_id = $12 AND id = $13",
        )
        .bind(&new_title_encrypted)
        .bind(&prepared.disk)
        .bind(&prepared.storage_path)
        .bind(&prepared.data_key_encrypted)
        .bind(&prepared.mime_type)
        .bind(prepared.size_bytes)
        .bind(&prepared.sha256)
        .bind(next_ver)
        .bind(next_state)
        .bind(clear_retention)
        .bind(actor_user_id)
        .bind(firm_id)
        .bind(document_id)
        .update()
        .await?;

        tx.query("INSERT INTO vault_access_logs (firm_id, document_id, user_id, action) VALUES ($1, $2, $3, 'upload')")
            .bind(firm_id)
            .bind(document_id)
            .bind(actor_user_id)
            .insert()
            .await?;

        let version = VaultDocumentVersion::query()
            .filter(VaultDocumentVersion::firm_id.eq(firm_id) & VaultDocumentVersion::id.eq(version_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(500))?;

        Ok((version, doc.confidentiality_level))
    }))
    .await;

    let (version, level) = match result {
        Ok(res) => res,
        Err(err) => {
            let _ = vault::discard_object(&prepared.storage_path).await;
            return Err(err);
        }
    };

    if level != crate::models::LEVEL_SIGILOSO {
        Box::pin(vault::dispatch_rag_index(firm_id, document_id)).await;
    }

    Ok(version)
}

pub async fn restore_version(
    firm_id: i64,
    document_id: i64,
    version_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    change_note: Option<&str>,
) -> laravel::Result<VaultDocumentVersion> {
    let target = VaultDocumentVersion::query()
        .filter(
            VaultDocumentVersion::firm_id.eq(firm_id)
                & VaultDocumentVersion::document_id.eq(document_id)
                & VaultDocumentVersion::id.eq(version_id)
                & VaultDocumentVersion::erased_at.is_null(),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let bytes = vault::read_version_bytes(&target).await?;

    let prepared = vault::prepare_version_bytes(firm_id, document_id, &target.mime_type, bytes).await?;
    let default_note = format!("Restaurada a versão v{}", target.version_number);
    let note_text = change_note
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&default_note);
    let note_encrypted = crypt::encrypt_string(note_text)?;

    let result = Box::pin(db::transaction(async |tx| {
        #[derive(FromRow)]
        struct LockedDoc {
            revision: i64,
            current_version_number: i32,
            lifecycle_state: String,
            requires_review: bool,
            confidentiality_level: String,
            title_encrypted: String,
            data_key_encrypted: String,
        }
        let Some(doc) = tx
            .query(
                "SELECT revision, current_version_number, lifecycle_state, requires_review,
                        confidentiality_level, title_encrypted, data_key_encrypted
                 FROM vault_documents
                 WHERE firm_id = $1 AND id = $2 AND deleted_at IS NULL AND erased_at IS NULL
                 FOR UPDATE",
            )
            .bind(firm_id)
            .bind(document_id)
            .select_one_as::<LockedDoc>()
            .await?
        else {
            return Err(laravel::abort(404));
        };

        crate::services::signing::ensure_no_open_request_in(tx, firm_id, document_id).await?;

        if doc.revision != expected_revision {
            return Err(laravel::abort_with(
                409,
                "Este documento foi atualizado em outra aba. Recarregue a página antes de restaurar a versão.",
            ));
        }

        let (next_state, clear_retention) = check_and_resolve_version_state_in(
            tx,
            firm_id,
            document_id,
            actor_user_id,
            &doc.lifecycle_state,
            doc.requires_review,
            "version",
        )
        .await?;

        let new_title_encrypted = vault::rewrap_title_for_new_data_key(
            firm_id,
            document_id,
            &doc.data_key_encrypted,
            &doc.title_encrypted,
            &prepared.data_key_encrypted,
        )?;

        let next_ver = doc.current_version_number + 1;
        let new_version_id = tx
            .query(
                "INSERT INTO vault_document_versions (
                    firm_id, document_id, version_number, disk, storage_path, data_key_encrypted,
                    mime_type, size_bytes, sha256, uploaded_by_id, change_note_encrypted, restored_from_version_id
                 )
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
                 RETURNING id",
            )
            .bind(firm_id)
            .bind(document_id)
            .bind(next_ver)
            .bind(&prepared.disk)
            .bind(&prepared.storage_path)
            .bind(&prepared.data_key_encrypted)
            .bind(&prepared.mime_type)
            .bind(prepared.size_bytes)
            .bind(&prepared.sha256)
            .bind(actor_user_id)
            .bind(note_encrypted)
            .bind(target.id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;

        tx.query(
            "UPDATE vault_documents
             SET title_encrypted = $1,
                 disk = $2,
                 storage_path = $3,
                 data_key_encrypted = $4,
                 mime_type = $5,
                 size_bytes = $6,
                 sha256 = $7,
                 current_version_number = $8,
                 lifecycle_state = $9::text,
                 retention_ends_on = CASE WHEN $10 THEN NULL ELSE retention_ends_on END,
                 draft_author_id = CASE WHEN $9::text = 'rascunho' THEN $11 ELSE draft_author_id END,
                 transcript_encrypted = NULL,
                 transcript_model = NULL,
                 transcribed_at = NULL,
                 last_integrity_check_at = NULL,
                 last_integrity_status = NULL,
                 revision = revision + 1,
                 updated_at = now()
             WHERE firm_id = $12 AND id = $13",
        )
        .bind(&new_title_encrypted)
        .bind(&prepared.disk)
        .bind(&prepared.storage_path)
        .bind(&prepared.data_key_encrypted)
        .bind(&prepared.mime_type)
        .bind(prepared.size_bytes)
        .bind(&prepared.sha256)
        .bind(next_ver)
        .bind(next_state)
        .bind(clear_retention)
        .bind(actor_user_id)
        .bind(firm_id)
        .bind(document_id)
        .update()
        .await?;

        tx.query("INSERT INTO vault_access_logs (firm_id, document_id, user_id, action) VALUES ($1, $2, $3, 'upload')")
            .bind(firm_id)
            .bind(document_id)
            .bind(actor_user_id)
            .insert()
            .await?;

        let version = VaultDocumentVersion::query()
            .filter(VaultDocumentVersion::firm_id.eq(firm_id) & VaultDocumentVersion::id.eq(new_version_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(500))?;

        Ok((version, doc.confidentiality_level))
    }))
    .await;

    let (version, level) = match result {
        Ok(res) => res,
        Err(err) => {
            let _ = vault::discard_object(&prepared.storage_path).await;
            return Err(err);
        }
    };

    if level != crate::models::LEVEL_SIGILOSO {
        Box::pin(vault::dispatch_rag_index(firm_id, document_id)).await;
    }

    Ok(version)
}

pub async fn verify_integrity(firm_id: i64, document: &VaultDocument, actor_user_id: i64) -> laravel::Result<bool> {
    let ok = vault::verify_object_integrity(
        firm_id,
        document.id,
        &document.disk,
        &document.storage_path,
        &document.data_key_encrypted,
        document.size_bytes,
        &document.sha256,
    )
    .await?;

    let status = if ok { "ok" } else { "corrupted" };
    db::query!(
        "UPDATE vault_documents
         SET last_integrity_check_at = now(), last_integrity_status = {status}, updated_at = now()
         WHERE firm_id = {firm_id} AND id = {document.id}
           AND erased_at IS NULL AND lifecycle_state <> 'descartado'"
    )
    .update()
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        if ok {
            "vault_document.integrity_verified"
        } else {
            "vault_document.integrity_failed"
        },
        Some("VaultDocument"),
        Some(document.id),
        json!({
            "version_number": document.current_version_number,
            "status": status,
        }),
    )
    .await?;

    Ok(ok)
}
