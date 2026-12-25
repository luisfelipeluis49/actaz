//! Create, edit and delete expert examinations (perícias, #30). Spec: `docs/domain/hearings.md`.

use laravel::auth::Authenticated;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::civil;
use laravel::validation::ValidatesRequest;
use serde_json::json;

use super::cases::BrlAmountRule;
use super::court_events::{ensure_responsible, find_visible_case, linkable_case, may_manage, parse_local_instant};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{ExpertExamination, ExpertExaminationPolicy, User, record_activity};
use crate::support::money::parse_brl_cents;

const SUBJECT_TYPE: &str = "ExpertExamination";

#[laravel::input]
pub struct ExaminationForm {
    #[validate(required.message("Selecione o processo."))]
    pub legal_case_id: i64,
    #[validate(
        required.message("Informe o nome do perito."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub expert_name: String,
    #[validate(max_length(255).message("Use no máximo :max caracteres."))]
    pub specialty: Option<String>,
    #[validate(date.message("Informe uma data válida."))]
    pub appointment_order_date: Option<civil::Date>,
    #[validate(date_format("%Y-%m-%dT%H:%M").message("Informe data e hora válidas."))]
    pub examination_at: Option<String>,
    #[validate(max_length(500).message("Use no máximo :max caracteres."))]
    pub examination_place: Option<String>,
    #[validate(date.message("Informe uma data válida."))]
    pub report_due_on: Option<civil::Date>,
    #[validate(max_length(255).message("Use no máximo :max caracteres."))]
    pub assistant_expert_name: Option<String>,
    #[validate(BrlAmountRule)]
    pub fee: Option<String>,
    #[validate(
        required.message("Selecione a situação."),
        one_of(["appointed", "scheduled", "report_filed", "concluded"]).message("Selecione uma situação válida.")
    )]
    pub status: String,
    pub responsible_user_id: Option<i64>,
    #[validate(max_length(10000).message("Use no máximo :max caracteres."))]
    pub notes: Option<String>,
}

impl ValidatesRequest for ExaminationForm {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        may_manage(request).await
    }
}

fn parse_examination_at(form: &ExaminationForm) -> laravel::Result<Option<laravel::time::Timestamp>> {
    form.examination_at
        .as_deref()
        .map(|value| parse_local_instant(value, "examination_at"))
        .transpose()
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<ExaminationForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ExpertExaminationPolicy::create, ctx.firm.id).await?;
    let legal_case = linkable_case(&user, ctx.firm.id, form.legal_case_id).await?;
    let examination_at = parse_examination_at(&form)?;
    ensure_responsible(&legal_case, form.responsible_user_id, None).await?;

    let examination = create!(ExpertExamination {
        firm_id: ctx.firm.id,
        legal_case_id: legal_case.id,
        responsible_user_id: form.responsible_user_id,
        created_by_id: Some(user.id),
        expert_name: form.expert_name,
        specialty: form.specialty,
        appointment_order_date: form.appointment_order_date,
        examination_at,
        examination_place: form.examination_place,
        report_due_on: form.report_due_on,
        assistant_expert_name: form.assistant_expert_name,
        fee_cents: form.fee.as_deref().and_then(parse_brl_cents),
        currency: "BRL",
        status: form.status,
        notes: form.notes,
    })
    .await?;

    record_created(&ctx, &user, &examination).await?;

    Ok(Redirect::back().with("status", "Perícia cadastrada."))
}

async fn record_created(ctx: &FirmContext, user: &User, examination: &ExpertExamination) -> laravel::Result<()> {
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "expert_examination.created",
        Some(SUBJECT_TYPE),
        Some(examination.id),
        json!({
            "legal_case_id": examination.legal_case_id,
            "status": examination.status,
            "examination_at": examination.examination_at,
            "report_due_on": examination.report_due_on,
        }),
    )
    .await?;
    Ok(())
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(examination_id): Params<i64>,
    Valid(form): Valid<ExaminationForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut examination = find_for_user(&user, ctx.firm.id, examination_id).await?;
    user.authorize(ExpertExaminationPolicy::update, &examination).await?;
    let legal_case = linkable_case(&user, ctx.firm.id, form.legal_case_id).await?;
    let examination_at = parse_examination_at(&form)?;
    let same_case = examination.legal_case_id == legal_case.id;
    let current = examination.responsible_user_id.filter(|_| same_case);
    ensure_responsible(&legal_case, form.responsible_user_id, current).await?;

    let before = examination.clone();
    update!(examination {
        legal_case_id: legal_case.id,
        responsible_user_id: form.responsible_user_id,
        expert_name: form.expert_name,
        specialty: form.specialty,
        appointment_order_date: form.appointment_order_date,
        examination_at: examination_at,
        examination_place: form.examination_place,
        report_due_on: form.report_due_on,
        assistant_expert_name: form.assistant_expert_name,
        fee_cents: form.fee.as_deref().and_then(parse_brl_cents),
        status: form.status,
        notes: form.notes,
    })
    .await?;

    log_changes(&ctx, &user, &before, &examination).await?;

    Ok(Redirect::back().with("status", "Perícia atualizada."))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(examination_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let examination = find_for_user(&user, ctx.firm.id, examination_id).await?;
    user.authorize(ExpertExaminationPolicy::delete, &examination).await?;

    let (id, legal_case_id) = (examination.id, examination.legal_case_id);
    examination.delete().await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "expert_examination.deleted",
        Some(SUBJECT_TYPE),
        Some(id),
        json!({ "legal_case_id": legal_case_id }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Perícia excluída."))
}

/// The firm's expert examination, or `404` when it belongs to another firm or to a case the user may not see.
pub async fn find_for_user(user: &User, firm_id: i64, examination_id: i64) -> laravel::Result<ExpertExamination> {
    let examination = ExpertExamination::query()
        .filter(ExpertExamination::id.eq(examination_id) & ExpertExamination::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    find_visible_case(user, firm_id, examination.legal_case_id).await?;
    Ok(examination)
}

fn changed_fields(before: &ExpertExamination, after: &ExpertExamination) -> Vec<&'static str> {
    let checks = [
        ("legal_case_id", before.legal_case_id != after.legal_case_id),
        ("expert_name", before.expert_name != after.expert_name),
        ("specialty", before.specialty != after.specialty),
        (
            "appointment_order_date",
            before.appointment_order_date != after.appointment_order_date,
        ),
        ("examination_at", before.examination_at != after.examination_at),
        ("examination_place", before.examination_place != after.examination_place),
        ("report_due_on", before.report_due_on != after.report_due_on),
        (
            "assistant_expert_name",
            before.assistant_expert_name != after.assistant_expert_name,
        ),
        ("fee_cents", before.fee_cents != after.fee_cents),
        ("status", before.status != after.status),
        (
            "responsible_user_id",
            before.responsible_user_id != after.responsible_user_id,
        ),
        ("notes", before.notes != after.notes),
    ];
    checks
        .into_iter()
        .filter(|(_, differs)| *differs)
        .map(|(name, _)| name)
        .collect()
}

/// Logs `expert_examination.updated` with changed field names (never values) and `*.status_changed`.
async fn log_changes(
    ctx: &FirmContext,
    user: &User,
    before: &ExpertExamination,
    after: &ExpertExamination,
) -> laravel::Result<()> {
    let fields = changed_fields(before, after);
    if !fields.is_empty() {
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "expert_examination.updated",
            Some(SUBJECT_TYPE),
            Some(after.id),
            json!({ "legal_case_id": after.legal_case_id, "fields": fields }),
        )
        .await?;
    }
    if before.status != after.status {
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "expert_examination.status_changed",
            Some(SUBJECT_TYPE),
            Some(after.id),
            json!({ "legal_case_id": after.legal_case_id, "from": before.status, "to": after.status }),
        )
        .await?;
    }
    Ok(())
}
