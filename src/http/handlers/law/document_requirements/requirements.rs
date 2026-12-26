use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::civil;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    Contact, DocumentRequirement, DocumentRequirementPolicy, EXPECTED_KINDS, LegalCase, LegalCasePolicy, User,
    record_activity,
};
use crate::services::crm_funnel::field_error;
use crate::services::portal;
use crate::support::lenient_encrypted::NotThePlaceholder;

#[laravel::input]
#[validate(authenticated)]
pub struct RequirementInput {
    /// A blank field arrives as `None`. Only an edit of an unreadable name may leave it blank.
    #[validate(NotThePlaceholder)]
    pub label: Option<String>,
    pub expected_kind: String,
    pub max_age_days: Option<i32>,
    #[validate(required.message("Selecione de quem é o documento."))]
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
    #[validate(NotThePlaceholder)]
    pub notes: Option<String>,
}

/// `keeps_label`: the stored name cannot be read, so the form shows it empty and may leave it so (#519).
fn validate_requirement_fields(
    input: &RequirementInput,
    keeps_label: bool,
) -> laravel::Result<(String, String, Option<i32>)> {
    let label = input.label.as_deref().unwrap_or_default().trim().to_string();
    if (label.is_empty() && !keeps_label) || label.chars().count() > 255 {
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

pub(super) async fn resolve_visible_case_and_authorize(
    user: &User,
    firm_id: i64,
    case_id: i64,
) -> laravel::Result<LegalCase> {
    let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    if !LegalCasePolicy::view(user, &legal_case).await {
        return Err(laravel::abort(404));
    }
    user.authorize(DocumentRequirementPolicy::manage, firm_id).await?;
    Ok(legal_case)
}

async fn find_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Contact> {
    Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id))
        .first()
        .await?
        .ok_or_else(|| field_error("contact_id", "Contato não encontrado no escritório."))
}

pub(super) fn case_redirect(case_id: i64) -> Redirect {
    Redirect::to(format!("/erp/juridico/cases/{case_id}"))
}

async fn record_created(
    firm_id: i64,
    user_id: i64,
    legal_case: &LegalCase,
    req: &DocumentRequirement,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(user_id),
        "document_requirement.created",
        Some("LegalCase"),
        Some(legal_case.id),
        serde_json::json!({ "requirement_id": req.id }),
    )
    .await?;
    Ok(())
}

pub(super) async fn store(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<RequirementInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = resolve_visible_case_and_authorize(&user, ctx.firm.id, case_id).await?;
    let (label, expected_kind, max_age_days) = validate_requirement_fields(&input, false)?;

    let contact = find_contact(ctx.firm.id, input.contact_id).await?;

    let req = create!(DocumentRequirement {
        firm_id: ctx.firm.id,
        legal_case_id: legal_case.id,
        contact_id: contact.id,
        vault_document_id: None::<i64>,
        label_encrypted: label,
        expected_kind: expected_kind,
        max_age_days: max_age_days,
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        created_by_id: Some(user.id),
    })
    .await?;

    record_created(ctx.firm.id, user.id, &legal_case, &req).await?;

    Ok(case_redirect(case_id))
}

/// What staff wrote to the former person is not for the new one.
async fn forget_former_person(mut req: DocumentRequirement, former_person: i64) -> laravel::Result<()> {
    update!(req {
        portal_instruction_encrypted: None::<String>,
        portal_client_message_encrypted: None::<String>,
        portal_due_on: None::<civil::Date>,
    })
    .await?;
    portal::withdraw_empty_notices(req.firm_id, former_person).await
}

pub(super) async fn update_requirement(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
    Valid(input): Valid<RequirementInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = resolve_visible_case_and_authorize(&user, ctx.firm.id, case_id).await?;
    let mut req = DocumentRequirement::find_in_case(ctx.firm.id, legal_case.id, id).await?;
    let keeps_label = req.label_encrypted.is_unreadable();
    let (label, expected_kind, max_age_days) = validate_requirement_fields(&input, keeps_label)?;
    let label = req
        .label_encrypted
        .after_form((!label.is_empty()).then_some(label))
        .await?;

    let contact = find_contact(ctx.firm.id, input.contact_id).await?;
    // The request in the portal was made to the person of before; staff ask the new one again.
    let former_person = req.contact_id;
    let same_person = contact.id == former_person;

    update!(req {
        label_encrypted: label,
        expected_kind: expected_kind,
        max_age_days: max_age_days,
        contact_id: contact.id,
        portal_requested: req.portal_requested && same_person,
    })
    .await?;
    if !same_person {
        forget_former_person(req, former_person).await?;
    }

    Ok(case_redirect(case_id))
}

pub(super) async fn destroy(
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
    portal::withdraw_empty_notices(ctx.firm.id, req.contact_id).await?;

    Ok(case_redirect(case_id))
}
