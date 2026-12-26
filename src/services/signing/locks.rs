use laravel::db::{Transaction, query};

use crate::models::LEVEL_NORMAL;

use super::{DocumentLock, RequestRow, SignerSecrets, invalid};

const UNREADABLE_SIGNER: &str = "O nome ou o e-mail guardado de um signatário está ilegível, e o documento não foi \
    enviado. Cancele esta solicitação e crie outra.";

/// A Vault document with an open signature request (`pending`, `sending` or `sent`) is frozen: a lifecycle change, a
/// new version, a restore, a reopening or a deletion would make the request's pinned bytes stale, and the signed PDF
/// would be discarded when the provider calls back. Callers hold the document's row lock, and
/// [`create`] and `finalize_signed` take the same lock, so the check and the change cannot interleave.
pub async fn ensure_no_open_request_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
) -> laravel::Result<()> {
    let open = tx
        .query(
            "SELECT EXISTS(SELECT 1 FROM signature_requests
                WHERE firm_id = $1 AND vault_document_id = $2 AND status IN ('pending', 'sending', 'sent'))",
        )
        .bind(firm_id)
        .bind(document_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if open {
        return Err(invalid(
            "document",
            "Este documento tem uma solicitação de assinatura em aberto. Cancele ou conclua a solicitação antes de alterá-lo.",
        ));
    }
    Ok(())
}

/// Reads a request without a lock (status checks that do not gate a mutation).
pub(super) async fn read_request(firm_id: i64, id: i64) -> laravel::Result<RequestRow> {
    query!(
        "SELECT status, revision, vault_document_id, vault_version_number, pre_sign_sha256,
                provider_ref, sent_by_user_id
            FROM signature_requests
            WHERE firm_id = {firm_id} AND id = {id}"
    )
    .select_as::<RequestRow>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))
}

/// Locks a request for the rest of the surrounding transaction.
pub(super) async fn lock_request(firm_id: i64, id: i64) -> laravel::Result<RequestRow> {
    query!(
        "SELECT status, revision, vault_document_id, vault_version_number, pre_sign_sha256,
                provider_ref, sent_by_user_id
            FROM signature_requests
            WHERE firm_id = {firm_id} AND id = {id}
            FOR UPDATE"
    )
    .select_as::<RequestRow>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))
}

/// Locks the Vault document and returns it, or `None` when it is erased or deleted.
pub(super) async fn lock_document(firm_id: i64, document_id: i64) -> laravel::Result<Option<DocumentLock>> {
    Ok(query!(
        "SELECT firm_id, current_version_number, lifecycle_state, confidentiality_level, legal_case_id, sha256,
                mime_type, title_encrypted, data_key_encrypted
            FROM vault_documents
            WHERE firm_id = {firm_id} AND id = {document_id} AND deleted_at IS NULL AND erased_at IS NULL
            FOR UPDATE"
    )
    .select_as::<DocumentLock>()
    .await?
    .into_iter()
    .next())
}

pub(super) async fn case_is_sealed(firm_id: i64, case_id: i64) -> laravel::Result<bool> {
    let sealed = query!("SELECT is_sealed FROM legal_cases WHERE firm_id = {firm_id} AND id = {case_id}")
        .scalar::<bool>()
        .await?;
    Ok(sealed.unwrap_or(true))
}

/// Confidentiality gate (AGENTS.md §5, ADR 0068): sigiloso and confidencial documents, and documents of a sealed case,
/// are indistinguishable from documents that do not exist. The caller maps `false` to a 404.
pub(super) async fn document_is_sendable(doc: &DocumentLock) -> laravel::Result<bool> {
    if doc.confidentiality_level != LEVEL_NORMAL {
        return Ok(false);
    }
    if let Some(case_id) = doc.legal_case_id
        && case_is_sealed(doc.firm_id, case_id).await?
    {
        return Ok(false);
    }
    Ok(true)
}

pub(super) async fn log_event(
    firm_id: i64,
    request_id: i64,
    action: &str,
    from: Option<&str>,
    to: Option<&str>,
    actor_user_id: Option<i64>,
) -> laravel::Result<()> {
    query!(
        "INSERT INTO signature_events (firm_id, request_id, action, from_status, to_status, actor_user_id)
            VALUES ({firm_id}, {request_id}, {action}, {from}, {to}, {actor_user_id})"
    )
    .statement()
    .await?;
    Ok(())
}

pub(super) async fn load_signers(firm_id: i64, request_id: i64) -> laravel::Result<Vec<(String, String)>> {
    let rows = query!(
        "SELECT id, name_encrypted, email_encrypted FROM signature_signers
            WHERE firm_id = {firm_id} AND request_id = {request_id} ORDER BY position"
    )
    .select_as::<SignerSecrets>()
    .await?;
    rows.iter().map(readable_signer).collect()
}

/// A document never goes to a provider with a signer missing or wrong (#519).
fn readable_signer(row: &SignerSecrets) -> laravel::Result<(String, String)> {
    let name = row.name_encrypted.read("signature_signers", row.id);
    let email = row.email_encrypted.read("signature_signers", row.id);
    match (name, email) {
        (Ok(Some(name)), Ok(Some(email))) => Ok((name.clone(), email.clone())),
        _ => Err(laravel::abort_with(422, UNREADABLE_SIGNER)),
    }
}

/// The contact a signer belongs to, always of `firm_id`. An explicit id must exist in the firm (else a validation error,
/// never a hint about other firms); with none, the oldest non-anonymized contact with the same e-mail is used.
pub(super) async fn resolve_signer_contact(
    firm_id: i64,
    explicit: Option<i64>,
    email_lower: &str,
) -> laravel::Result<Option<i64>> {
    if let Some(contact_id) = explicit {
        let found = query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id}")
            .scalar::<i64>()
            .await?;
        return match found {
            Some(id) => Ok(Some(id)),
            None => Err(invalid("signers", "Contato do signatário não encontrado.")),
        };
    }
    query!(
        "SELECT id FROM contacts
            WHERE firm_id = {firm_id} AND anonymized_at IS NULL AND lower(email) = {email_lower}
            ORDER BY id LIMIT 1"
    )
    .scalar::<i64>()
    .await
}
