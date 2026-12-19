use laravel::auth::Authenticated;
use laravel::crypt;
use laravel::model::update;
use laravel::prelude::*;

use super::requirements::{AttachInput, DecisionInput, resolve_visible_case_and_authorize};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    DocumentRequirement, DocumentRequirementPolicy, User, VaultDocument, VaultDocumentPolicy, record_activity,
};
use crate::services::crm_funnel::field_error;
use crate::services::document_validation;
use crate::services::vault::{self, MAX_DOCUMENT_BYTES, NewDocument};

pub(super) async fn upload(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
    request: super::super::secure_upload::SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = resolve_visible_case_and_authorize(&user, ctx.firm.id, case_id).await?;
    user.authorize(VaultDocumentPolicy::upload, &ctx.firm.id).await?;
    let mut req = DocumentRequirement::find_in_case(ctx.firm.id, legal_case.id, id).await?;

    let input = super::super::secure_upload::parse(request, "file", MAX_DOCUMENT_BYTES).await?;
    let title = input
        .fields
        .get("title")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| req.label_encrypted.as_str().to_string());
    if title.chars().count() > 255 {
        return Err(field_error("title", "Use até 255 caracteres."));
    }

    let doc = vault::store_bytes(
        ctx.firm.id,
        NewDocument {
            title: &title,
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(req.contact_id),
            uploaded_by_id: Some(user.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        input.bytes,
    )
    .await?;

    document_validation::validate(&user, &mut req, &doc).await?;
    Ok(Redirect::to(format!("/erp/juridico/processos/{case_id}")))
}

pub(super) async fn attach(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
    Valid(input): Valid<AttachInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = resolve_visible_case_and_authorize(&user, ctx.firm.id, case_id).await?;
    user.authorize(VaultDocumentPolicy::view, &ctx.firm.id).await?;
    let mut req = DocumentRequirement::find_in_case(ctx.firm.id, legal_case.id, id).await?;

    let doc = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(ctx.firm.id)
                & VaultDocument::id.eq(input.vault_document_id)
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null(),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    if !doc.is_visible_to(&user).await?
        || doc
            .legal_case_id
            .is_some_and(|doc_case_id| doc_case_id != legal_case.id)
    {
        return Err(laravel::abort(404));
    }

    document_validation::validate(&user, &mut req, &doc).await?;
    Ok(Redirect::to(format!("/erp/juridico/processos/{case_id}")))
}

pub(super) async fn revalidate(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = resolve_visible_case_and_authorize(&user, ctx.firm.id, case_id).await?;
    let mut req = DocumentRequirement::find_in_case(ctx.firm.id, legal_case.id, id).await?;

    let Some(doc_id) = req.vault_document_id else {
        return Err(field_error(
            "vault_document_id",
            "Anexe ou envie um documento antes de validar.",
        ));
    };

    let doc = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(ctx.firm.id)
                & VaultDocument::id.eq(doc_id)
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null(),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !doc.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }

    document_validation::validate(&user, &mut req, &doc).await?;
    Ok(Redirect::to(format!("/erp/juridico/processos/{case_id}")))
}

fn decision_status(raw: &str) -> laravel::Result<&str> {
    let status = raw.trim();
    if status != "validado" && status != "recusado" {
        return Err(field_error(
            "status",
            "Decisão inválida: escolha 'validado' ou 'recusado'.",
        ));
    }
    Ok(status)
}

fn encrypted_notes(notes: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(notes) = notes.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if notes.chars().count() > 1000 {
        return Err(field_error("notes", "Use até 1000 caracteres."));
    }
    Ok(Some(crypt::encrypt_string(notes)?))
}

pub(super) async fn decide(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
    Valid(input): Valid<DecisionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = resolve_visible_case_and_authorize(&user, ctx.firm.id, case_id).await?;
    let mut req = DocumentRequirement::find_in_case(ctx.firm.id, legal_case.id, id).await?;
    user.authorize(DocumentRequirementPolicy::decide, &req).await?;

    let status = decision_status(&input.status)?;
    let notes_encrypted = encrypted_notes(input.notes.as_deref())?;

    update!(req {
        status: status.to_string(),
        reviewed_by_id: Some(user.id),
        reviewed_at: Some(laravel::now()),
        review_notes_encrypted: notes_encrypted,
    })
    .await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        if status == "validado" {
            "document_requirement.validated"
        } else {
            "document_requirement.rejected"
        },
        Some("legal_case"),
        Some(legal_case.id),
        serde_json::json!({ "requirement_id": req.id }),
    )
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/processos/{case_id}")))
}
