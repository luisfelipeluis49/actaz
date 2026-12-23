//! Transitions that leave a document unsettled: `incerta`, `nao_localizada`, and identity conflicts,
//! each guarded by `revision` (B1, H3) (#439, ADR 0086).

use laravel::{crypt, db};
use serde_json::json;

use crate::models::record_activity;

use super::issuance_finalize::audit_nfse_event;
use super::provider::{AuthorizedNote, NfseEnvironment, NfseProvider};

pub(super) async fn mark_uncertain(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    code: Option<&str>,
    message: Option<&str>,
) -> laravel::Result<()> {
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'incerta', rejection_code = COALESCE({code}, rejection_code),
             rejection_message = COALESCE({message}, rejection_message),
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
        "finance.nfse.uncertain",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id }),
    )
    .await;
    Ok(())
}

/// Transitions `incerta` -> active `nao_localizada` after the provider clearly did not find it (H3).
pub(super) async fn mark_not_found(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    environment: &str,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let text = provider.not_found_text(NfseEnvironment::from_db(environment));
    let (msg, guidance) = (text.message, text.guidance);
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'nao_localizada', rejection_code = 'NAO_LOCALIZADA',
             rejection_message = {msg}, rejection_guidance = {guidance},
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'incerta' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    let _ = record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.not_found_on_lookup",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id }),
    )
    .await;
    Ok(())
}

/// Keeps the document in `incerta` when the note found on the authority does not match our invoice,
/// while STILL storing the returned XML and access key encrypted so no authorized answer is discarded (B1, #4).
#[allow(clippy::too_many_arguments)]
pub(super) async fn mark_identity_conflict(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    note: &AuthorizedNote,
    detail: &str,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(&note.xml)?;
    let (access_key, nfse_number) = (note.access_key.as_deref(), note.nfse_number.as_deref());
    let issued_at = note.issued_at;
    let guidance = provider.texts().identity_conflict_guidance;
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'incerta',
             access_key = COALESCE({access_key}, access_key),
             nfse_number = COALESCE({nfse_number}, nfse_number),
             issued_at = COALESCE({issued_at}, issued_at),
             authorized_xml_encrypted = {enc_xml},
             rejection_code = 'CONFLITO_NOTA',
             rejection_message = {detail}, rejection_guidance = {guidance},
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status IN ('enviando', 'incerta') AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    audit_nfse_event(
        firm_id,
        actor_id,
        doc_id,
        "finance.nfse.identity_conflict",
        json!({ "nfse_document_id": doc_id }),
    )
    .await;
    Ok(())
}

pub(super) async fn touch_last_checked(firm_id: i64, doc_id: i64, expected_rev: i64) -> laravel::Result<()> {
    let updated = db::query!(
        "UPDATE nfse_documents
         SET last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

/// Stores what the authority answered when a lookup did not settle the question; the document
/// stays where it is and can be looked up again. A known identity conflict keeps its own explanation.
pub(super) async fn note_unclear_lookup(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    code: &str,
    message: &str,
) -> laravel::Result<()> {
    let updated = db::query!(
        "UPDATE nfse_documents
         SET rejection_code = CASE WHEN rejection_code = 'CONFLITO_NOTA' THEN rejection_code ELSE {code} END,
             rejection_message = CASE WHEN rejection_code = 'CONFLITO_NOTA' THEN rejection_message ELSE {message} END,
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'incerta' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}
