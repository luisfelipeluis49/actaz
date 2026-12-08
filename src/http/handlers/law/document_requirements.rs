use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::crypt;
use laravel::db;
use laravel::http::middleware::LimitUploads;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::http::middleware::secure_upload_csrf;
use crate::models::{
    Contact, ContactPolicy, DocumentRequirement, DocumentRequirementPolicy, DocumentValidationResult, EXPECTED_KINDS,
    LegalCase, LegalCasePolicy, User, VaultDocument, VaultDocumentPolicy, expected_kind_label_pt, record_activity,
};
use crate::services::crm_funnel::field_error;
use crate::services::document_validation;
use crate::services::vault::{self, MAX_DOCUMENT_BYTES, NewDocument};

pub fn routes(route: &mut Router) {
    route.post("/erp/juridico/processos/{case_id}/documentos-exigidos", store);
    route.put(
        "/erp/juridico/processos/{case_id}/documentos-exigidos/{id}",
        update_requirement,
    );
    route.delete("/erp/juridico/processos/{case_id}/documentos-exigidos/{id}", destroy);
    route
        .post(
            "/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/upload",
            upload,
        )
        .middleware(LimitUploads::megabytes(11))
        .middleware(secure_upload_csrf);
    route.post(
        "/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/vincular",
        attach,
    );
    route.post(
        "/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/validar",
        revalidate,
    );
    route.post(
        "/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/decisao",
        decide,
    );
}

#[derive(Serialize)]
pub struct DocumentRequirementView {
    pub id: i64,
    pub label: String,
    pub expected_kind: String,
    pub expected_kind_label: &'static str,
    pub max_age_days: Option<i32>,
    pub status: String,
    pub manual_validation: bool,
    pub contact_id: i64,
    pub contact_name: Option<String>,
    pub vault_document_id: Option<i64>,
    pub vault_document_title: Option<String>,
    pub reviewed_by_name: Option<String>,
    pub reviewed_at: Option<laravel::time::Timestamp>,
    pub review_notes: Option<String>,
    pub latest_result: Option<ValidationResultView>,
    pub history: Vec<ValidationResultView>,
    pub portal_requested: bool,
    pub portal_instruction: Option<String>,
    pub portal_due_on: Option<laravel::time::civil::Date>,
    pub portal_client_message: Option<String>,
}

#[derive(Serialize)]
pub struct ValidationResultView {
    pub id: i64,
    pub vault_document_id: i64,
    pub outcome: String,
    pub detected_kind: String,
    pub detected_kind_label: &'static str,
    pub kind_matches: Option<bool>,
    pub legibility: String,
    pub detected_issue_date: Option<String>,
    pub detected_expiry_date: Option<String>,
    pub age_days: Option<i32>,
    pub within_max_age: Option<bool>,
    pub holder_name_matches: String,
    pub completeness: String,
    pub confidence: String,
    pub issues: Vec<String>,
    pub summary: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub request_id: Option<String>,
    pub created_at: laravel::time::Timestamp,
}

#[derive(Serialize)]
pub struct ExpectedKindOption {
    pub value: &'static str,
    pub label: &'static str,
}

#[derive(Serialize)]
pub struct CaseContactOption {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize)]
pub struct CaseVaultOption {
    pub id: i64,
    pub title: String,
    pub mime_type: String,
}

pub fn expected_kind_options() -> Vec<ExpectedKindOption> {
    EXPECTED_KINDS
        .iter()
        .map(|&value| ExpectedKindOption {
            value,
            label: expected_kind_label_pt(value),
        })
        .collect()
}

pub async fn dossier_section(
    user: &User,
    legal_case: &LegalCase,
) -> laravel::Result<(
    Vec<DocumentRequirementView>,
    Vec<CaseContactOption>,
    Vec<CaseVaultOption>,
)> {
    let firm_id = legal_case.firm_id;
    let requirements = DocumentRequirement::query()
        .filter(DocumentRequirement::firm_id.eq(firm_id) & DocumentRequirement::legal_case_id.eq(legal_case.id))
        .order_by(DocumentRequirement::id.asc())
        .get()
        .await?;

    let req_ids: Vec<i64> = requirements.iter().map(|r| r.id).collect();
    let results = if req_ids.is_empty() {
        Vec::new()
    } else {
        DocumentValidationResult::query()
            .filter(
                DocumentValidationResult::firm_id.eq(firm_id) & DocumentValidationResult::requirement_id.is_in(req_ids),
            )
            .order_by(DocumentValidationResult::id.desc())
            .get()
            .await?
    };

    let mut results_by_req: HashMap<i64, Vec<ValidationResultView>> = HashMap::new();
    for res in results {
        let issues: Vec<String> = serde_json::from_str(res.issues_json_encrypted.as_str()).unwrap_or_default();
        let summary = res.summary_encrypted.as_ref().map(|s| s.as_str().to_string());
        let detected_kind_label = expected_kind_label_pt(&res.detected_kind);
        results_by_req
            .entry(res.requirement_id)
            .or_default()
            .push(ValidationResultView {
                id: res.id,
                vault_document_id: res.vault_document_id,
                outcome: res.outcome,
                detected_kind: res.detected_kind,
                detected_kind_label,
                kind_matches: res.kind_matches,
                legibility: res.legibility,
                detected_issue_date: res.detected_issue_date.map(|d| d.to_string()),
                detected_expiry_date: res.detected_expiry_date.map(|d| d.to_string()),
                age_days: res.age_days,
                within_max_age: res.within_max_age,
                holder_name_matches: res.holder_name_matches,
                completeness: res.completeness,
                confidence: res.confidence,
                issues,
                summary,
                provider: res.provider,
                model: res.model,
                request_id: res.request_id,
                created_at: res.created_at,
            });
    }

    let contact_ids: Vec<i64> = requirements.iter().map(|r| r.contact_id).collect();
    let mut contact_names: HashMap<i64, String> = HashMap::new();
    if !contact_ids.is_empty() {
        for c in Contact::query()
            .filter(Contact::firm_id.eq(firm_id) & Contact::id.is_in(contact_ids))
            .get()
            .await?
        {
            contact_names.insert(c.id, c.name);
        }
    }

    let reviewer_ids: Vec<i64> = requirements.iter().filter_map(|r| r.reviewed_by_id).collect();
    let mut reviewer_names: HashMap<i64, String> = HashMap::new();
    if !reviewer_ids.is_empty() {
        for u in User::query().filter(User::id.is_in(reviewer_ids)).get().await? {
            reviewer_names.insert(u.id, u.name);
        }
    }

    let doc_ids: Vec<i64> = requirements.iter().filter_map(|r| r.vault_document_id).collect();
    let mut doc_titles: HashMap<i64, String> = HashMap::new();
    if !doc_ids.is_empty() {
        for d in VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.is_in(doc_ids))
            .get()
            .await?
        {
            if d.deleted_at.is_none() && d.erased_at.is_none() && d.is_visible_to(user).await? {
                let title = vault::title(&d).unwrap_or_else(|_| format!("Documento #{}", d.id));
                doc_titles.insert(d.id, title);
            }
        }
    }

    let mut views = Vec::with_capacity(requirements.len());
    for req in requirements {
        let mut history = results_by_req.remove(&req.id).unwrap_or_default();
        let latest_result = if history.is_empty() {
            None
        } else {
            Some(history.remove(0))
        };
        views.push(DocumentRequirementView {
            id: req.id,
            label: req.label_encrypted.as_str().to_string(),
            expected_kind_label: expected_kind_label_pt(&req.expected_kind),
            expected_kind: req.expected_kind,
            max_age_days: req.max_age_days,
            status: req.status,
            manual_validation: req.manual_validation,
            contact_id: req.contact_id,
            contact_name: contact_names.get(&req.contact_id).cloned(),
            vault_document_id: req.vault_document_id,
            vault_document_title: req.vault_document_id.and_then(|id| doc_titles.get(&id).cloned()),
            reviewed_by_name: req.reviewed_by_id.and_then(|id| reviewer_names.get(&id).cloned()),
            reviewed_at: req.reviewed_at,
            review_notes: req.review_notes_encrypted.as_ref().map(|n| n.as_str().to_string()),
            latest_result,
            history,
            portal_requested: req.portal_requested,
            portal_instruction: req
                .portal_instruction_encrypted
                .as_ref()
                .map(|v| v.as_str().to_string()),
            portal_due_on: req.portal_due_on,
            portal_client_message: req
                .portal_client_message_encrypted
                .as_ref()
                .map(|v| v.as_str().to_string()),
        });
    }

    let contacts = if ContactPolicy::view_any(user, firm_id).await {
        Contact::query()
            .filter(Contact::firm_id.eq(firm_id))
            .order_by(Contact::name)
            .limit(100)
            .get()
            .await?
            .into_iter()
            .map(|c| CaseContactOption { id: c.id, name: c.name })
            .collect()
    } else if let Some(cid) = legal_case.contact_id {
        Contact::query()
            .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(cid))
            .get()
            .await?
            .into_iter()
            .map(|c| CaseContactOption { id: c.id, name: c.name })
            .collect()
    } else {
        Vec::new()
    };

    let vault_docs = if VaultDocumentPolicy::view(user, &firm_id).await {
        let raw_docs = VaultDocument::query()
            .filter(
                VaultDocument::firm_id.eq(firm_id)
                    & VaultDocument::deleted_at.is_null()
                    & VaultDocument::erased_at.is_null()
                    & (VaultDocument::legal_case_id.eq(Some(legal_case.id)) | VaultDocument::legal_case_id.is_null()),
            )
            .order_by(VaultDocument::id.desc())
            .limit(100)
            .get()
            .await?;
        let mut out = Vec::new();
        for d in raw_docs {
            if d.is_visible_to(user).await? {
                out.push(CaseVaultOption {
                    id: d.id,
                    title: vault::title(&d).unwrap_or_else(|_| format!("Documento #{}", d.id)),
                    mime_type: d.mime_type,
                });
            }
        }
        out
    } else {
        Vec::new()
    };

    Ok((views, contacts, vault_docs))
}

#[laravel::input]
#[validate(authenticated)]
pub struct RequirementInput {
    pub label: String,
    pub expected_kind: String,
    pub max_age_days: Option<i32>,
    pub contact_id: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AttachInput {
    pub vault_document_id: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DecisionInput {
    pub status: String,
    pub notes: Option<String>,
}

fn validate_requirement_fields(input: &RequirementInput) -> laravel::Result<(String, String, Option<i32>)> {
    let label = input.label.trim().to_string();
    if label.is_empty() || label.chars().count() > 255 {
        return Err(field_error("label", "Informe um nome com até 255 caracteres."));
    }
    let expected_kind = input.expected_kind.trim().to_string();
    if !EXPECTED_KINDS.contains(&expected_kind.as_str()) {
        return Err(field_error("expected_kind", "Selecione um tipo de documento válido."));
    }
    if let Some(days) = input.max_age_days
        && days <= 0
    {
        return Err(field_error(
            "max_age_days",
            "A idade máxima em dias deve ser maior que zero.",
        ));
    }
    Ok((label, expected_kind, input.max_age_days))
}

async fn resolve_visible_case_and_authorize(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<LegalCase> {
    let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    if !LegalCasePolicy::view(user, &legal_case).await {
        return Err(laravel::abort(404));
    }
    user.authorize(DocumentRequirementPolicy::manage, firm_id).await?;
    Ok(legal_case)
}

async fn store(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<RequirementInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = resolve_visible_case_and_authorize(&user, ctx.firm.id, case_id).await?;
    let (label, expected_kind, max_age_days) = validate_requirement_fields(&input)?;

    let contact = Contact::query()
        .filter(Contact::firm_id.eq(ctx.firm.id) & Contact::id.eq(input.contact_id))
        .first()
        .await?
        .ok_or_else(|| field_error("contact_id", "Contato não encontrado no escritório."))?;

    let label_encrypted = crypt::encrypt_string(&label)?;
    let req = create!(DocumentRequirement {
        firm_id: ctx.firm.id,
        legal_case_id: legal_case.id,
        contact_id: contact.id,
        vault_document_id: None::<i64>,
        label_encrypted: label_encrypted,
        expected_kind: expected_kind,
        max_age_days: max_age_days,
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(user.id),
    })
    .await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "document_requirement.created",
        Some("legal_case"),
        Some(legal_case.id),
        serde_json::json!({ "requirement_id": req.id }),
    )
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/processos/{case_id}")))
}

async fn update_requirement(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
    Valid(input): Valid<RequirementInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = resolve_visible_case_and_authorize(&user, ctx.firm.id, case_id).await?;
    let mut req = DocumentRequirement::find_in_case(ctx.firm.id, legal_case.id, id).await?;
    let (label, expected_kind, max_age_days) = validate_requirement_fields(&input)?;

    let contact = Contact::query()
        .filter(Contact::firm_id.eq(ctx.firm.id) & Contact::id.eq(input.contact_id))
        .first()
        .await?
        .ok_or_else(|| field_error("contact_id", "Contato não encontrado no escritório."))?;

    let label_encrypted = crypt::encrypt_string(&label)?;
    update!(req {
        label_encrypted: label_encrypted,
        expected_kind: expected_kind,
        max_age_days: max_age_days,
        contact_id: contact.id,
    })
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/processos/{case_id}")))
}

async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = resolve_visible_case_and_authorize(&user, ctx.firm.id, case_id).await?;
    let req = DocumentRequirement::find_in_case(ctx.firm.id, legal_case.id, id).await?;

    db::transaction(async |_| {
        db::query!("SET LOCAL actaz.erasure = 'on'").statement().await?;
        db::query!(
            "DELETE FROM document_validation_results WHERE firm_id = {ctx.firm.id} AND requirement_id = {req.id}"
        )
        .delete()
        .await?;
        db::query!("DELETE FROM document_requirements WHERE firm_id = {ctx.firm.id} AND id = {req.id}")
            .delete()
            .await?;
        Ok(())
    })
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/processos/{case_id}")))
}

async fn upload(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
    request: super::secure_upload::SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = resolve_visible_case_and_authorize(&user, ctx.firm.id, case_id).await?;
    user.authorize(VaultDocumentPolicy::upload, &ctx.firm.id).await?;
    let mut req = DocumentRequirement::find_in_case(ctx.firm.id, legal_case.id, id).await?;

    let input = super::secure_upload::parse(request, "file", MAX_DOCUMENT_BYTES).await?;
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

async fn attach(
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

async fn revalidate(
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

async fn decide(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
    Valid(input): Valid<DecisionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = resolve_visible_case_and_authorize(&user, ctx.firm.id, case_id).await?;
    let mut req = DocumentRequirement::find_in_case(ctx.firm.id, legal_case.id, id).await?;
    user.authorize(DocumentRequirementPolicy::decide, &req).await?;

    let status = input.status.trim();
    if status != "validado" && status != "recusado" {
        return Err(field_error(
            "status",
            "Decisão inválida: escolha 'validado' ou 'recusado'.",
        ));
    }

    let notes_encrypted = match input.notes.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(notes) => {
            if notes.chars().count() > 1000 {
                return Err(field_error("notes", "Use até 1000 caracteres."));
            }
            Some(crypt::encrypt_string(notes)?)
        }
        None => None,
    };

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
