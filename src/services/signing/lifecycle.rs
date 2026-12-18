use std::sync::Arc;

use laravel::db::{self, query};
use serde_json::json;
use subtle::ConstantTimeEq;

use crate::models::record_activity;
use crate::models::signature::{
    STATUS_CANCELLED, STATUS_FAILED, STATUS_PENDING, STATUS_REFUSED, STATUS_SENDING, STATUS_SENT, STATUS_SIGNED,
};
use crate::models::vault_document::{STATE_APROVADO, STATE_ASSINADO};
use crate::services::vault;

use super::locks::{document_is_sendable, lock_document, lock_request, log_event, read_request};
use super::send::{mark_failed, mark_failed_in_tx};
use super::{
    DocumentLock, PDF_MIME, ProviderState, RequestRow, SIGNED_REASON, STALE_SENDING_MINUTES, SUBJECT_TYPE, Signer,
    check_revision, conflict, sha256_hex,
};

/// Cancels a pending or sent request. A sent request is cancelled locally only: the provider-side cancellation is a
/// known gap (see the PR body).
pub async fn cancel(firm_id: i64, actor_user_id: i64, id: i64, expected_revision: i64) -> laravel::Result<()> {
    Box::pin(db::transaction(async |_| {
        let row = lock_request(firm_id, id).await?;
        check_revision(&row, expected_revision)?;
        // A `sending` request is cancellable only once it is stale: a crash between the claim and the provider call
        // leaves it there, and a live send still owns it for a few minutes.
        let stale_sending = row.status == STATUS_SENDING && is_stale(firm_id, id).await?;
        if row.status != STATUS_PENDING && row.status != STATUS_SENT && !stale_sending {
            return Err(conflict("Esta solicitação já foi encerrada."));
        }
        let cancelled = STATUS_CANCELLED;
        query!(
            "UPDATE signature_requests SET status = {cancelled}, cancelled_by_user_id = {actor_user_id},
                    cancelled_at = now(), revision = revision + 1, updated_at = now()
                WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
        log_event(
            firm_id,
            id,
            "cancelada",
            Some(&row.status),
            Some(cancelled),
            Some(actor_user_id),
        )
        .await?;
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "signature.cancelled",
            Some(SUBJECT_TYPE),
            Some(id),
            json!({ "from_status": row.status }),
        )
        .await?;
        Ok(())
    }))
    .await
}

/// Whether the request has not been touched for longer than [`STALE_SENDING_MINUTES`].
async fn is_stale(firm_id: i64, id: i64) -> laravel::Result<bool> {
    Ok(query!(
        "SELECT updated_at < now() - make_interval(mins => {STALE_SENDING_MINUTES})
            FROM signature_requests WHERE firm_id = {firm_id} AND id = {id}"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false))
}

/// Asks the provider for the current state of a sent request and applies it. Idempotent: a request that is no longer
/// `sent` is returned unchanged. Used by the callback and by the manual "consultar" action.
pub async fn consult(firm_id: i64, id: i64, signer: &Arc<dyn Signer>) -> laravel::Result<String> {
    let row = read_request(firm_id, id).await?;
    if row.status != STATUS_SENT {
        return Ok(row.status);
    }
    let Some(provider_ref) = row.provider_ref.clone() else {
        return Ok(row.status);
    };

    match signer.fetch(&provider_ref).await? {
        ProviderState::Pending => Ok(STATUS_SENT.to_string()),
        ProviderState::Refused => finalize_refused(firm_id, id).await,
        ProviderState::Signed(bytes) => finalize_signed(firm_id, id, bytes).await,
    }
}

async fn finalize_refused(firm_id: i64, id: i64) -> laravel::Result<String> {
    Box::pin(db::transaction(async |_| {
        let row = lock_request(firm_id, id).await?;
        if row.status != STATUS_SENT {
            return Ok(row.status);
        }
        let refused = STATUS_REFUSED;
        query!(
            "UPDATE signature_requests SET status = {refused}, revision = revision + 1, updated_at = now()
                WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
        log_event(firm_id, id, "recusada", Some(STATUS_SENT), Some(refused), None).await?;
        Ok(refused.to_string())
    }))
    .await
}

enum SignedOutcome {
    Attached { document_id: i64 },
    Unchanged(String),
}

/// Attaches the signed PDF as a NEW Vault version and moves the document to `assinado`. The bytes are stored before
/// the transaction and discarded if it does not commit. If the document changed while signing, nothing is attached
/// and the request becomes `failed`.
pub(super) async fn finalize_signed(firm_id: i64, id: i64, bytes: Vec<u8>) -> laravel::Result<String> {
    let pre = read_request(firm_id, id).await?;
    if pre.status != STATUS_SENT {
        return Ok(pre.status);
    }
    let Some(document_id) = pre.vault_document_id else {
        mark_failed(firm_id, id, "documento_removido", None).await?;
        return Ok(STATUS_FAILED.to_string());
    };
    if vault::sniff_mime(&bytes) != Some(PDF_MIME) {
        mark_failed(firm_id, id, "arquivo_invalido", None).await?;
        return Ok(STATUS_FAILED.to_string());
    }
    let signed_sha = sha256_hex(&bytes);
    let prepared = vault::prepare_version_bytes(firm_id, document_id, PDF_MIME, bytes).await?;

    let outcome = Box::pin(db::transaction(async |_| {
        attach_signed_version(firm_id, id, document_id, &prepared, &signed_sha).await
    }))
    .await;

    match outcome {
        Ok(SignedOutcome::Attached { document_id }) => {
            vault::dispatch_rag_index(firm_id, document_id).await;
            Ok(STATUS_SIGNED.to_string())
        }
        Ok(SignedOutcome::Unchanged(status)) => {
            let _ = vault::discard_object(&prepared.storage_path).await;
            Ok(status)
        }
        Err(err) => {
            let _ = vault::discard_object(&prepared.storage_path).await;
            Err(err)
        }
    }
}

/// The transactional part of [`finalize_signed`]: attaches the stored bytes as the document's next version.
async fn attach_signed_version(
    firm_id: i64,
    id: i64,
    document_id: i64,
    prepared: &vault::PreparedVersion,
    signed_sha: &str,
) -> laravel::Result<SignedOutcome> {
    let row = lock_request(firm_id, id).await?;
    if row.status != STATUS_SENT {
        return Ok(SignedOutcome::Unchanged(row.status));
    }
    let Some(doc) = lock_document(firm_id, document_id).await? else {
        mark_failed_in_tx(firm_id, id, &row.status, "documento_removido", None).await?;
        return Ok(SignedOutcome::Unchanged(STATUS_FAILED.to_string()));
    };
    if !still_pinned(&row, &doc).await? {
        mark_failed_in_tx(firm_id, id, &row.status, "documento_alterado", None).await?;
        return Ok(SignedOutcome::Unchanged(STATUS_FAILED.to_string()));
    }

    let version_id = store_signed_version(firm_id, id, document_id, &doc, &row, prepared, signed_sha).await?;
    let details = json!({ "document_id": document_id, "version_id": version_id });
    record_activity(
        Some(firm_id),
        None,
        "signature.signed",
        Some(SUBJECT_TYPE),
        Some(id),
        details,
    )
    .await?;
    Ok(SignedOutcome::Attached { document_id })
}

/// Writes the signed bytes as the document's next version and marks the request signed; returns the version id.
async fn store_signed_version(
    firm_id: i64,
    id: i64,
    document_id: i64,
    doc: &DocumentLock,
    row: &RequestRow,
    prepared: &vault::PreparedVersion,
    signed_sha: &str,
) -> laravel::Result<i64> {
    let new_title = vault::rewrap_title_for_new_data_key(
        firm_id,
        document_id,
        &doc.data_key_encrypted,
        &doc.title_encrypted,
        &prepared.data_key_encrypted,
    )?;
    let next_version = doc.current_version_number + 1;
    let actor = row.sent_by_user_id;
    let version_id = insert_signed_version(firm_id, document_id, next_version, actor, prepared).await?;
    promote_document(firm_id, document_id, next_version, &new_title, prepared).await?;
    log_signed_transition(firm_id, document_id, actor, &doc.lifecycle_state).await?;
    mark_request_signed(firm_id, id, signed_sha, version_id).await?;
    Ok(version_id)
}

/// The document is still the approved, sendable version the request was pinned to.
async fn still_pinned(row: &RequestRow, doc: &DocumentLock) -> laravel::Result<bool> {
    Ok(doc.lifecycle_state == STATE_APROVADO
        && doc.current_version_number == row.vault_version_number
        && doc.sha256 == row.pre_sign_sha256
        && document_is_sendable(doc).await?)
}

async fn insert_signed_version(
    firm_id: i64,
    document_id: i64,
    next_version: i32,
    actor: Option<i64>,
    prepared: &vault::PreparedVersion,
) -> laravel::Result<i64> {
    let (disk, path, key) = (&prepared.disk, &prepared.storage_path, &prepared.data_key_encrypted);
    let (mime, size, sha) = (&prepared.mime_type, prepared.size_bytes, &prepared.sha256);
    query!(
        "INSERT INTO vault_document_versions (
            firm_id, document_id, version_number, disk, storage_path, data_key_encrypted,
            mime_type, size_bytes, sha256, uploaded_by_id, change_note_encrypted)
            VALUES ({firm_id}, {document_id}, {next_version}, {disk}, {path}, {key}, {mime}, {size}, {sha},
                    {actor}, NULL)
            RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

/// Points the Vault document at the signed version and moves it to `assinado`.
async fn promote_document(
    firm_id: i64,
    document_id: i64,
    next_version: i32,
    new_title: &str,
    prepared: &vault::PreparedVersion,
) -> laravel::Result<()> {
    let (disk, path, key) = (&prepared.disk, &prepared.storage_path, &prepared.data_key_encrypted);
    let (mime, size, sha) = (&prepared.mime_type, prepared.size_bytes, &prepared.sha256);
    let signed_state = STATE_ASSINADO;
    query!(
        "UPDATE vault_documents
            SET title_encrypted = {new_title}, disk = {disk}, storage_path = {path}, data_key_encrypted = {key},
                mime_type = {mime}, size_bytes = {size}, sha256 = {sha}, current_version_number = {next_version},
                lifecycle_state = {signed_state}, transcript_encrypted = NULL, transcript_model = NULL,
                transcribed_at = NULL, last_integrity_check_at = NULL, last_integrity_status = NULL,
                revision = revision + 1, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {document_id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn log_signed_transition(
    firm_id: i64,
    document_id: i64,
    actor: Option<i64>,
    from_state: &str,
) -> laravel::Result<()> {
    let signed_state = STATE_ASSINADO;
    let reason = laravel::crypt::encrypt_string(SIGNED_REASON)?;
    query!(
        "INSERT INTO vault_document_lifecycle_logs
            (firm_id, document_id, user_id, from_state, to_state, reason_encrypted, outside_platform_signed)
            VALUES ({firm_id}, {document_id}, {actor}, {from_state}, {signed_state}, {reason}, FALSE)"
    )
    .statement()
    .await?;
    Ok(())
}

async fn mark_request_signed(firm_id: i64, id: i64, signed_sha: &str, version_id: i64) -> laravel::Result<()> {
    let signed = STATUS_SIGNED;
    query!(
        "UPDATE signature_requests SET status = {signed}, signed_sha256 = {signed_sha},
                signed_version_id = {version_id}, signed_at = now(), revision = revision + 1, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    query!(
        "UPDATE signature_signers SET status = 'signed', signed_at = now()
            WHERE firm_id = {firm_id} AND request_id = {id}"
    )
    .update()
    .await?;
    log_event(firm_id, id, "assinada", Some(STATUS_SENT), Some(signed), None).await
}

/// The callback. The provider reference finds the request; the per-request secret must match its stored hash, in
/// constant time. Unknown references and wrong secrets both return the same 404, so probing reveals nothing.
pub async fn handle_callback(provider_ref: &str, secret: &str, signer: &Arc<dyn Signer>) -> laravel::Result<()> {
    let found =
        query!("SELECT id, firm_id, callback_token_sha256 FROM signature_requests WHERE provider_ref = {provider_ref}")
            .select_as::<(i64, i64, Option<String>)>()
            .await?
            .into_iter()
            .next();
    let Some((id, firm_id, stored)) = found else {
        return Err(laravel::abort(404));
    };
    let presented = sha256_hex(secret.as_bytes());
    let matches = stored
        .as_deref()
        .is_some_and(|stored| bool::from(stored.as_bytes().ct_eq(presented.as_bytes())));
    if !matches {
        return Err(laravel::abort(404));
    }
    consult(firm_id, id, signer).await?;
    Ok(())
}
