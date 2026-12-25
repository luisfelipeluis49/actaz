//! The files the client sent for the firm's requests: listed on the case page, downloaded one by one (#519).

use std::collections::HashMap;

use laravel::http::Download;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;

use super::{ClientMeta, PortalClient, requirement_portal_status_pt};
use crate::http::handlers::law::vault::{download_name, extension_of};
use crate::models::{DocumentRequirement, LegalCase, VaultDocument};
use crate::services::portal::{self, AuthenticatedPortalClient};
use crate::services::vault;

#[derive(Serialize)]
pub(super) struct PortalOwnFileView {
    id: i64,
    sent_at: Timestamp,
    format: String,
    status_label: &'static str,
}

/// The client's files per request, newest first. The request's status is that of the file it points to; the others were
/// replaced.
pub(super) async fn own_files(
    client: &AuthenticatedPortalClient,
    case_id: i64,
    requests: &[DocumentRequirement],
) -> laravel::Result<HashMap<i64, Vec<PortalOwnFileView>>> {
    let documents = VaultDocument::query()
        .filter(vault::sent_by_client(client.firm.id, client.contact.id) & VaultDocument::legal_case_id.eq(case_id))
        .order_by(VaultDocument::created_at.desc())
        .order_by(VaultDocument::id.desc())
        .get()
        .await?;
    let mut files: HashMap<i64, Vec<PortalOwnFileView>> = HashMap::new();
    for document in documents {
        let Some(request) = requests.iter().find(|r| Some(r.id) == document.portal_requirement_id) else {
            continue;
        };
        files
            .entry(request.id)
            .or_default()
            .push(own_file_view(&document, request));
    }
    Ok(files)
}

fn own_file_view(document: &VaultDocument, request: &DocumentRequirement) -> PortalOwnFileView {
    let current = request.vault_document_id == Some(document.id);
    PortalOwnFileView {
        id: document.id,
        sent_at: document.created_at,
        format: extension_of(&document.mime_type).to_uppercase(),
        status_label: if current {
            requirement_portal_status_pt(&request.status)
        } else {
            "Substituído"
        },
    }
}

/// The client's own file, while its case is released and its request still stands.
async fn find_own_file(client: &AuthenticatedPortalClient, id: i64) -> laravel::Result<(VaultDocument, LegalCase)> {
    let (firm_id, contact_id) = (client.firm.id, client.contact.id);
    let document = VaultDocument::query()
        .filter(vault::sent_by_client(firm_id, contact_id) & VaultDocument::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let (Some(case_id), Some(request_id)) = (document.legal_case_id, document.portal_requirement_id) else {
        return Err(laravel::abort(404));
    };
    let legal_case = LegalCase::find_released_to_client(firm_id, contact_id, case_id).await?;
    let request_stands = DocumentRequirement::query()
        .filter(
            DocumentRequirement::firm_id.eq(firm_id)
                & DocumentRequirement::id.eq(request_id)
                & DocumentRequirement::contact_id.eq(contact_id)
                & DocumentRequirement::legal_case_id.eq(legal_case.id)
                & DocumentRequirement::portal_requested.eq(true),
        )
        .exists()
        .await?;
    if !request_stands {
        return Err(laravel::abort(404));
    }
    Ok((document, legal_case))
}

pub async fn download_own_file(
    PortalClient(client): PortalClient,
    meta: ClientMeta,
    Params(id): Params<i64>,
) -> laravel::Result<Response> {
    let (document, legal_case) = find_own_file(&client, id).await?;
    let (mime_type, bytes) = vault::original_contents(&document).await?;
    portal::record_audit(
        client.firm.id,
        Some(client.contact.id),
        Some(legal_case.id),
        None,
        "portal.document.downloaded",
        meta.ip.as_deref(),
        meta.user_agent.as_deref(),
        json!({ "requirement_id": document.portal_requirement_id, "vault_document_id": document.id }),
    )
    .await?;
    // The title comes from the name of the request, which the client reads on the page.
    let name = download_name(&document, Some(&legal_case), &mime_type, None)?;
    Ok(Download::new(name, bytes)
        .content_type(mime_type)
        .with_headers([
            ("x-content-type-options", "nosniff"),
            ("cache-control", "private, no-store"),
        ])
        .into_response())
}
