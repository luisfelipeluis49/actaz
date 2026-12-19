use crate::http::handlers::law::secure_upload;
use crate::models::{DocumentRequirement, LegalCase};
use crate::services::crm_funnel::field_error;
use crate::services::document_validation;
use crate::services::portal::{self, AuthenticatedPortalClient};
use crate::services::vault::{self, MAX_DOCUMENT_BYTES, NewDocument};
use laravel::prelude::*;
use serde_json::json;

use super::{ClientMeta, PortalClient, enforce_firm_upload_limit};

pub async fn upload_document(
    PortalClient(client): PortalClient,
    meta: ClientMeta,
    Params(req_id): Params<i64>,
    request: secure_upload::SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    enforce_firm_upload_limit(client.firm.id).await?;
    Box::pin(store_upload(&client, &meta, req_id, request)).await
}

/// The client's requested document and its case, both visible on the portal and still open for an upload.
async fn find_open_requirement(
    client: &AuthenticatedPortalClient,
    req_id: i64,
) -> laravel::Result<(DocumentRequirement, LegalCase)> {
    let req = DocumentRequirement::query()
        .filter(
            DocumentRequirement::firm_id.eq(client.firm.id)
                & DocumentRequirement::id.eq(req_id)
                & DocumentRequirement::contact_id.eq(client.contact.id)
                & DocumentRequirement::portal_requested.eq(true),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let legal_case = LegalCase::query()
        .filter(
            LegalCase::firm_id.eq(client.firm.id)
                & LegalCase::id.eq(req.legal_case_id)
                & LegalCase::contact_id.eq(Some(client.contact.id))
                & LegalCase::portal_enabled.eq(true)
                & LegalCase::is_sealed.eq(false),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    if !matches!(req.status.as_str(), "pendente" | "requer_atencao" | "recusado") {
        return Err(field_error("file", "Esta solicitação já foi recebida ou validada."));
    }
    Ok((req, legal_case))
}

async fn store_requirement_document(
    client: &AuthenticatedPortalClient,
    legal_case: &LegalCase,
    req: &DocumentRequirement,
    bytes: Vec<u8>,
) -> laravel::Result<crate::models::VaultDocument> {
    let title = format!("Portal — {}", req.label_encrypted.as_str());
    Box::pin(vault::store_bytes(
        client.firm.id,
        NewDocument {
            title: &title,
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(client.contact.id),
            uploaded_by_id: None,
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: false,
        },
        bytes,
    ))
    .await
}

async fn store_upload(
    client: &AuthenticatedPortalClient,
    meta: &ClientMeta,
    req_id: i64,
    request: secure_upload::SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let (mut req, legal_case) = find_open_requirement(client, req_id).await?;

    let input = secure_upload::parse(request, "file", MAX_DOCUMENT_BYTES).await?;
    let doc = store_requirement_document(client, &legal_case, &req, input.bytes).await?;

    Box::pin(document_validation::validate_from_portal(&mut req, &doc)).await?;
    record_portal_upload_capture(
        client.firm.id,
        &client.contact,
        meta,
        req.id,
        doc.id,
        req.label_encrypted.as_str(),
    )
    .await?;

    Box::pin(portal::record_audit(
        client.firm.id,
        Some(client.contact.id),
        Some(legal_case.id),
        None,
        "portal.document.uploaded",
        meta.ip.as_deref(),
        meta.user_agent.as_deref(),
        json!({ "requirement_id": req.id, "vault_document_id": doc.id }),
    ))
    .await?;

    Ok(Redirect::to(format!("/portal/processos/{}", legal_case.id)).with("status", "Documento enviado com sucesso."))
}

async fn record_portal_upload_capture(
    firm_id: i64,
    contact: &crate::models::Contact,
    meta: &ClientMeta,
    req_id: i64,
    doc_id: i64,
    label: &str,
) -> laravel::Result<()> {
    Box::pin(async move {
        crate::services::channel_capture::capture(
            firm_id,
            crate::services::channel_capture::CaptureChannel::ClientPortal,
            crate::services::channel_capture::CaptureSender {
                contact_id: Some(contact.id),
                name: Some(contact.name.clone()),
                email: contact.email.clone(),
                email_verified: contact.email.is_some(),
                ip_address: meta.ip.clone(),
                user_agent: meta.user_agent.clone(),
                ..Default::default()
            },
            crate::services::channel_capture::CapturePayload {
                entry_point: Some(format!("portal_request:{req_id}")),
                external_id: Some(format!("portal_upload:{req_id}:{doc_id}")),
                subject: Some(format!("Documento enviado no portal: {label}")),
                interaction_kind: Some("documentos".to_owned()),
                portal_requirement_id: Some(req_id),
                needs_human_reply: true,
                ..Default::default()
            },
        )
        .await?;
        Ok(())
    })
    .await
}
