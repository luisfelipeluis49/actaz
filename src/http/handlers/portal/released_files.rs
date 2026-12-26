//! Documents of the firm that staff released to the client: listed at the case, downloaded one by one (#519).

use laravel::http::Download;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use super::{ClientMeta, PortalClient, enforce_client_download_limit};
use crate::http::handlers::law::vault::extension_of;
use crate::models::VaultDocumentVersion;
use crate::services::portal::{self, AuthenticatedPortalClient, ReleasedDocument};
use crate::services::vault;
use crate::support::file_name::file_stem;

#[derive(Serialize)]
pub(super) struct PortalReleasedFileView {
    /// Random. The number of the document in the Vault stays inside the firm.
    id: String,
    name: String,
    format: String,
    released_at: Timestamp,
}

/// What the client may download at this case, newest first.
pub(super) async fn released_files(
    client: &AuthenticatedPortalClient,
    case_id: i64,
) -> laravel::Result<Vec<PortalReleasedFileView>> {
    let documents = portal::released_documents(client.firm.id, client.contact.id, Some(case_id), None).await?;
    Ok(documents
        .into_iter()
        .map(|document| PortalReleasedFileView {
            format: extension_of(&document.mime_type).to_uppercase(),
            name: document.name_for_client(),
            released_at: document.released_at,
            id: document.public_id,
        })
        .collect())
}

/// The version that was released, also when the firm added a newer one.
async fn released_bytes(firm_id: i64, document: &ReleasedDocument) -> laravel::Result<Vec<u8>> {
    let version = VaultDocumentVersion::query()
        .filter(
            VaultDocumentVersion::firm_id.eq(firm_id)
                & VaultDocumentVersion::document_id.eq(document.vault_document_id)
                & VaultDocumentVersion::version_number.eq(document.version_number)
                & VaultDocumentVersion::erased_at.is_null(),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    vault::read_version_bytes(&version).await
}

pub async fn download_released_file(
    PortalClient(client): PortalClient,
    meta: ClientMeta,
    Params(public_id): Params<String>,
) -> laravel::Result<Response> {
    let (firm_id, contact_id) = (client.firm.id, client.contact.id);
    let document = portal::find_released_document(firm_id, contact_id, &public_id).await?;
    enforce_client_download_limit(firm_id, contact_id).await?;
    let bytes = released_bytes(firm_id, &document).await?;
    portal::record_download(firm_id, contact_id, &public_id, meta.as_pair()).await?;
    let extension = extension_of(&document.mime_type);
    let stem = document
        .file_name()
        .and_then(|name| file_stem(name, extension))
        .unwrap_or_else(|| "documento".to_owned());
    Ok(Download::new(format!("{stem}.{extension}"), bytes)
        .content_type(document.mime_type)
        .with_headers([
            ("x-content-type-options", "nosniff"),
            ("cache-control", "private, no-store"),
        ])
        .into_response())
}
