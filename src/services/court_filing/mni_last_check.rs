//! What is read again right before a petition leaves (#457, ADR 0079).
//!
//! The package was checked when it was claimed. After that the send waits for a place, for the documents and for the
//! certificate reader, up to `PREPARATION_TIMEOUT_SECS`. In that time someone can seal the case, and the petition
//! would leave as a public one. Every refusal here means that nothing was sent.

use laravel::db;

use crate::models::{FilingMemberCpf, LEVEL_SIGILOSO};
use crate::services::court_filing::mni_cert::{CERTIFICATE_CPF_MISMATCH, CERTIFICATE_CPF_NOT_RECORDED};
use crate::services::court_filing::{CourtFilerError, FilingRequest};

const CHECK_FAILED: &str = "claim_check_failed";

/// Refuses when the secrecy of the case or of a document is not the one the lawyer confirmed.
pub(super) async fn ensure_secrecy_unchanged(request: &FilingRequest) -> Result<(), CourtFilerError> {
    let (sealed, level) = case_secrecy(request.firm_id, request.legal_case_id).await?;
    let sealed = sealed || level == LEVEL_SIGILOSO;
    if sealed != request.case_is_sealed || level != request.case_confidentiality_level {
        return Err(CourtFilerError::validation("case_secrecy_changed"));
    }
    for attachment in &request.attachments {
        let level = document_level(request.firm_id, attachment.vault_document_id).await?;
        if level != attachment.confidentiality_level {
            return Err(CourtFilerError::validation("attachment_secrecy_changed"));
        }
    }
    Ok(())
}

async fn case_secrecy(firm_id: i64, case_id: i64) -> Result<(bool, String), CourtFilerError> {
    db::query!("SELECT is_sealed, confidentiality_level FROM legal_cases WHERE firm_id = {firm_id} AND id = {case_id}")
        .select_one_as::<(bool, String)>()
        .await
        .map_err(|_| CourtFilerError::failure(CHECK_FAILED, true))?
        .ok_or_else(|| CourtFilerError::validation("case_secrecy_changed"))
}

async fn document_level(firm_id: i64, document_id: i64) -> Result<String, CourtFilerError> {
    db::query!(
        "SELECT confidentiality_level FROM vault_documents
         WHERE firm_id = {firm_id} AND id = {document_id} AND deleted_at IS NULL AND erased_at IS NULL"
    )
    .scalar::<String>()
    .await
    .map_err(|_| CourtFilerError::failure(CHECK_FAILED, true))?
    .ok_or_else(|| CourtFilerError::validation("attachment_missing_from_vault"))
}

/// Refuses a certificate of another person, also one that was stored before the CPF of the member was recorded.
/// `certificate_cpf` was read from the certificate itself.
pub(super) async fn ensure_own_certificate(
    firm_id: i64,
    user_id: i64,
    certificate_cpf: Option<&str>,
) -> Result<(), CourtFilerError> {
    let recorded = FilingMemberCpf::for_member(firm_id, user_id)
        .await
        .map_err(|_| CourtFilerError::failure(CHECK_FAILED, true))?
        .ok_or_else(|| CourtFilerError::validation(CERTIFICATE_CPF_NOT_RECORDED))?;
    // One that cannot be read proves nothing: it must be recorded again (#519).
    let recorded_cpf = recorded.cpf.read("filing_member_cpfs", recorded.id).ok().flatten();
    let recorded_cpf = recorded_cpf.ok_or_else(|| CourtFilerError::validation(CERTIFICATE_CPF_NOT_RECORDED))?;
    if certificate_cpf != Some(recorded_cpf.as_str()) {
        return Err(CourtFilerError::validation(CERTIFICATE_CPF_MISMATCH));
    }
    Ok(())
}
