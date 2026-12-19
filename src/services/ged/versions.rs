use laravel::crypt;
use laravel::db::{self, FromRow, Transaction};
use serde_json::json;

use crate::models::{
    STATE_APROVADO, STATE_ARQUIVADO, STATE_ASSINADO, STATE_DESCARTADO, STATE_EM_ASSINATURA, STATE_EM_REVISAO,
    STATE_RASCUNHO, STATE_RETENCAO, STATE_SOLICITADO, VaultDocument, VaultDocumentVersion, record_activity,
};
use crate::services::crm_funnel::field_error;
use crate::services::vault::{self, PreparedVersion};

#[derive(FromRow)]
struct LockedVersionDoc {
    revision: i64,
    current_version_number: i32,
    lifecycle_state: String,
    requires_review: bool,
    confidentiality_level: String,
    title_encrypted: String,
    data_key_encrypted: String,
}

/// Arguments shared by uploading and restoring a version.
struct VersionCommit {
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    note_encrypted: Option<String>,
}

/// What a new version writes onto the `vault_documents` row.
struct VersionState {
    title_encrypted: String,
    next_ver: i32,
    next_state: &'static str,
    clear_retention: bool,
}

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
        STATE_ARQUIVADO => resolve_archived_version(tx, firm_id, document_id, actor_user_id, doc_requires_review).await,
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

/// A new version on an archived document reopens it for review when the firm or document requires review.
async fn resolve_archived_version(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    doc_requires_review: bool,
) -> laravel::Result<(&'static str, bool)> {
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

    let commit = VersionCommit {
        firm_id,
        document_id,
        actor_user_id,
        expected_revision,
        note_encrypted,
    };
    let result = Box::pin(db::transaction(async |tx| upload_in_tx(tx, commit, &prepared).await)).await;
    finish_version_commit(result, &prepared, firm_id, document_id).await
}

async fn upload_in_tx(
    tx: &mut Transaction<'_>,
    commit: VersionCommit,
    prepared: &PreparedVersion,
) -> laravel::Result<(VaultDocumentVersion, String)> {
    let doc = lock_for_new_version(tx, commit.firm_id, commit.document_id).await?;
    if doc.revision != commit.expected_revision {
        return Err(laravel::abort_with(
            409,
            "Este documento foi atualizado em outra aba. Recarregue a página antes de enviar nova versão.",
        ));
    }

    let state = resolve_version_state(tx, &commit, &doc, prepared, "file").await?;
    let version_id = insert_uploaded_version(tx, &commit, prepared, state.next_ver).await?;
    update_document_for_version(tx, &commit, prepared, &state).await?;
    log_version_access(tx, &commit).await?;
    let version = reload_version(commit.firm_id, version_id).await?;
    Ok((version, doc.confidentiality_level))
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
    let note_encrypted = encrypt_restore_note(change_note, &target)?;

    let commit = VersionCommit {
        firm_id,
        document_id,
        actor_user_id,
        expected_revision,
        note_encrypted: Some(note_encrypted),
    };
    let result = Box::pin(db::transaction(async |tx| {
        restore_in_tx(tx, commit, &prepared, target.id).await
    }))
    .await;
    finish_version_commit(result, &prepared, firm_id, document_id).await
}

/// The restore note is the caller's note, or "Restaurada a versão vN" when none was given.
fn encrypt_restore_note(change_note: Option<&str>, target: &VaultDocumentVersion) -> laravel::Result<String> {
    let default_note = format!("Restaurada a versão v{}", target.version_number);
    let note_text = change_note
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&default_note);
    crypt::encrypt_string(note_text)
}

async fn restore_in_tx(
    tx: &mut Transaction<'_>,
    commit: VersionCommit,
    prepared: &PreparedVersion,
    restored_from_id: i64,
) -> laravel::Result<(VaultDocumentVersion, String)> {
    let doc = lock_for_new_version(tx, commit.firm_id, commit.document_id).await?;
    if doc.revision != commit.expected_revision {
        return Err(laravel::abort_with(
            409,
            "Este documento foi atualizado em outra aba. Recarregue a página antes de restaurar a versão.",
        ));
    }

    let state = resolve_version_state(tx, &commit, &doc, prepared, "version").await?;
    let new_version_id = insert_restored_version(tx, &commit, prepared, state.next_ver, restored_from_id).await?;
    update_document_for_version(tx, &commit, prepared, &state).await?;
    log_version_access(tx, &commit).await?;
    let version = reload_version(commit.firm_id, new_version_id).await?;
    Ok((version, doc.confidentiality_level))
}

/// Locks the document for a new version and rejects it while a signing request is open.
async fn lock_for_new_version(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
) -> laravel::Result<LockedVersionDoc> {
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
        .select_one_as::<LockedVersionDoc>()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    crate::services::signing::ensure_no_open_request_in(tx, firm_id, document_id).await?;
    Ok(doc)
}

async fn resolve_version_state(
    tx: &mut Transaction<'_>,
    commit: &VersionCommit,
    doc: &LockedVersionDoc,
    prepared: &PreparedVersion,
    field: &str,
) -> laravel::Result<VersionState> {
    let (next_state, clear_retention) = check_and_resolve_version_state_in(
        tx,
        commit.firm_id,
        commit.document_id,
        commit.actor_user_id,
        &doc.lifecycle_state,
        doc.requires_review,
        field,
    )
    .await?;

    let title_encrypted = vault::rewrap_title_for_new_data_key(
        commit.firm_id,
        commit.document_id,
        &doc.data_key_encrypted,
        &doc.title_encrypted,
        &prepared.data_key_encrypted,
    )?;

    Ok(VersionState {
        title_encrypted,
        next_ver: doc.current_version_number + 1,
        next_state,
        clear_retention,
    })
}

async fn insert_uploaded_version(
    tx: &mut Transaction<'_>,
    commit: &VersionCommit,
    prepared: &PreparedVersion,
    next_ver: i32,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO vault_document_versions (
            firm_id, document_id, version_number, disk, storage_path, data_key_encrypted,
            mime_type, size_bytes, sha256, uploaded_by_id, change_note_encrypted
         )
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         RETURNING id",
    )
    .bind(commit.firm_id)
    .bind(commit.document_id)
    .bind(next_ver)
    .bind(&prepared.disk)
    .bind(&prepared.storage_path)
    .bind(&prepared.data_key_encrypted)
    .bind(&prepared.mime_type)
    .bind(prepared.size_bytes)
    .bind(&prepared.sha256)
    .bind(commit.actor_user_id)
    .bind(commit.note_encrypted.clone())
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

async fn insert_restored_version(
    tx: &mut Transaction<'_>,
    commit: &VersionCommit,
    prepared: &PreparedVersion,
    next_ver: i32,
    restored_from_id: i64,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO vault_document_versions (
            firm_id, document_id, version_number, disk, storage_path, data_key_encrypted,
            mime_type, size_bytes, sha256, uploaded_by_id, change_note_encrypted, restored_from_version_id
         )
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
         RETURNING id",
    )
    .bind(commit.firm_id)
    .bind(commit.document_id)
    .bind(next_ver)
    .bind(&prepared.disk)
    .bind(&prepared.storage_path)
    .bind(&prepared.data_key_encrypted)
    .bind(&prepared.mime_type)
    .bind(prepared.size_bytes)
    .bind(&prepared.sha256)
    .bind(commit.actor_user_id)
    .bind(commit.note_encrypted.clone())
    .bind(restored_from_id)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

const UPDATE_DOCUMENT_FOR_VERSION_SQL: &str = "UPDATE vault_documents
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
     WHERE firm_id = $12 AND id = $13";

async fn update_document_for_version(
    tx: &mut Transaction<'_>,
    commit: &VersionCommit,
    prepared: &PreparedVersion,
    state: &VersionState,
) -> laravel::Result<()> {
    tx.query(UPDATE_DOCUMENT_FOR_VERSION_SQL)
        .bind(&state.title_encrypted)
        .bind(&prepared.disk)
        .bind(&prepared.storage_path)
        .bind(&prepared.data_key_encrypted)
        .bind(&prepared.mime_type)
        .bind(prepared.size_bytes)
        .bind(&prepared.sha256)
        .bind(state.next_ver)
        .bind(state.next_state)
        .bind(state.clear_retention)
        .bind(commit.actor_user_id)
        .bind(commit.firm_id)
        .bind(commit.document_id)
        .update()
        .await?;
    Ok(())
}

async fn log_version_access(tx: &mut Transaction<'_>, commit: &VersionCommit) -> laravel::Result<()> {
    tx.query("INSERT INTO vault_access_logs (firm_id, document_id, user_id, action) VALUES ($1, $2, $3, 'upload')")
        .bind(commit.firm_id)
        .bind(commit.document_id)
        .bind(commit.actor_user_id)
        .insert()
        .await?;
    Ok(())
}

async fn reload_version(firm_id: i64, version_id: i64) -> laravel::Result<VaultDocumentVersion> {
    VaultDocumentVersion::query()
        .filter(VaultDocumentVersion::firm_id.eq(firm_id) & VaultDocumentVersion::id.eq(version_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

/// Discards the uploaded object when the commit failed; otherwise queues RAG indexing unless the level is sigiloso.
async fn finish_version_commit(
    result: laravel::Result<(VaultDocumentVersion, String)>,
    prepared: &PreparedVersion,
    firm_id: i64,
    document_id: i64,
) -> laravel::Result<VaultDocumentVersion> {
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

    log_integrity_check(firm_id, actor_user_id, document, ok).await?;

    Ok(ok)
}

async fn log_integrity_check(
    firm_id: i64,
    actor_user_id: i64,
    document: &VaultDocument,
    ok: bool,
) -> laravel::Result<()> {
    let status = if ok { "ok" } else { "corrupted" };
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
    Ok(())
}
