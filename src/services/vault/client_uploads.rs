//! Files a client sent in the portal, as the client may see them again (#519, ADR 0058).

use laravel::db;

use super::read_version_bytes;
use crate::models::{LEVEL_SIGILOSO, VaultDocument, VaultDocumentVersion};

/// Notes that the client of the portal sent this file for a request. Nothing else may set it.
pub async fn mark_sent_by_client(document: &mut VaultDocument, requirement_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE vault_documents SET portal_requirement_id = {requirement_id}
         WHERE firm_id = {document.firm_id} AND id = {document.id}"
    )
    .update()
    .await?;
    document.portal_requirement_id = Some(requirement_id);
    Ok(())
}

/// Condition for `VaultDocument` queries: the files this contact sent and may open. A file staff made `sigiloso`,
/// deleted or erased is not among them.
pub fn sent_by_client(firm_id: i64, contact_id: i64) -> db::Condition {
    VaultDocument::firm_id.eq(firm_id)
        & VaultDocument::contact_id.eq(Some(contact_id))
        & VaultDocument::portal_requirement_id.is_not_null()
        & VaultDocument::uploaded_by_id.is_null()
        & VaultDocument::deleted_at.is_null()
        & VaultDocument::erased_at.is_null()
        & VaultDocument::confidentiality_level.ne(LEVEL_SIGILOSO)
}

/// The file as the client sent it: its first version, never one the firm added later.
pub async fn original_contents(document: &VaultDocument) -> laravel::Result<(String, Vec<u8>)> {
    let version = VaultDocumentVersion::query()
        .filter(
            VaultDocumentVersion::firm_id.eq(document.firm_id)
                & VaultDocumentVersion::document_id.eq(document.id)
                & VaultDocumentVersion::version_number.eq(1)
                & VaultDocumentVersion::uploaded_by_id.is_null()
                & VaultDocumentVersion::erased_at.is_null(),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let bytes = read_version_bytes(&version).await?;
    Ok((version.mime_type, bytes))
}
