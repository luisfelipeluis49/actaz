//! Deadlines derived from an expert examination (Art. 465 §1º and Art. 477 §1º CPC, #30).
//!
//! Always an explicit user action: the rule fixes the length (15 business days), the kind and the citation; the
//! user confirms the trigger (the intimation, never the order or filing date) and the engine (#24) computes every
//! date through `create_deadline_for_case`. Nothing here does date math (AGENTS.md rule 5).

use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::time::civil;
use laravel::validation::ValidatesRequest;
use serde_json::json;

use super::court_events::{field_error, find_visible_case, may_manage};
use super::expert_examinations::find_for_user;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline::{NewDeadline, court_for, create_deadline_for_case};
use crate::models::expert_examination::DerivedDeadlineRule;
use crate::models::{DeadlinePolicy, ExpertExaminationPolicy, FirmUser, User, record_activity};
use crate::support::deadlines::{CourtRef, DeadlineRequest, DoubledReason, TriggerKind};

#[laravel::input]
pub struct DerivedDeadlineForm {
    #[validate(
        required.message("Selecione o prazo a criar."),
        one_of("art_465_1", "art_477_1").message("Selecione um prazo válido.")
    )]
    pub rule: String,
    #[validate(
        required.message("Informe o título do prazo."),
        max_length(200).message("Use no máximo :max caracteres.")
    )]
    pub title: String,
    #[validate(required.message("Selecione o marco inicial."))]
    pub trigger_kind: TriggerKind,
    #[validate(required.message("Informe a data da intimação."))]
    pub trigger_date: civil::Date,
    pub doubled_reason: Option<DoubledReason>,
    pub assignee_id: Option<i64>,
    #[validate(max_length(40).message("Use no máximo :max caracteres."))]
    pub court_ref: Option<String>,
    #[validate(
        required.message("Informe a antecedência do prazo interno."),
        min_value(0).message("A antecedência não pode ser negativa."),
        max_value(30).message("A antecedência deve ser de no máximo 30 dias úteis.")
    )]
    pub soft_offset_days: u32,
}

impl ValidatesRequest for DerivedDeadlineForm {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        may_manage(request).await
    }
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(examination_id): Params<i64>,
    Valid(form): Valid<DerivedDeadlineForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let examination = find_for_user(&user, ctx.firm.id, examination_id).await?;
    user.authorize(ExpertExaminationPolicy::update, &examination).await?;
    user.authorize(DeadlinePolicy::create, ctx.firm.id).await?;
    let legal_case = find_visible_case(&user, ctx.firm.id, examination.legal_case_id).await?;

    let rule =
        DerivedDeadlineRule::parse(&form.rule).ok_or_else(|| field_error("rule", "Selecione um prazo válido."))?;
    let explicit_court = form.court_ref.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if explicit_court.is_some_and(|code| CourtRef::parse(code).is_none()) {
        return Err(field_error(
            "court_ref",
            "Informe o tribunal no formato J.TR do número CNJ (ex.: 8.26 para o TJSP).",
        ));
    }
    if let Some(assignee_id) = form.assignee_id
        && FirmUser::active_in_firm(assignee_id, ctx.firm.id).await?.is_none()
    {
        return Err(field_error(
            "assignee_id",
            "Selecione um responsável ativo do escritório.",
        ));
    }

    let request = DeadlineRequest {
        kind: rule.kind(),
        trigger_kind: form.trigger_kind,
        trigger_date: form.trigger_date,
        length: rule.length(),
        unit: rule.unit(),
        doubled_reason: form.doubled_reason,
        substantive_nature: None,
        court: court_for(explicit_court, &legal_case),
        soft_offset_days: form.soft_offset_days,
        alternate_trigger: None,
    };

    let deadline = create_deadline_for_case(
        &legal_case,
        &user,
        NewDeadline {
            title: cited_title(&form.title, rule),
            assignee_id: form.assignee_id,
            request,
        },
    )
    .await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "expert_examination.deadline_created",
        Some("ExpertExamination"),
        Some(examination.id),
        json!({
            "legal_case_id": legal_case.id,
            "deadline_id": deadline.id,
            "rule": rule.code(),
            "legal_basis": rule.legal_basis(),
        }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Prazo da perícia cadastrado."))
}

/// The deadline title always carries the statute it comes from.
fn cited_title(title: &str, rule: DerivedDeadlineRule) -> String {
    let title = title.trim();
    if title.contains(rule.legal_basis()) {
        title.to_string()
    } else {
        format!("{title} ({})", rule.legal_basis())
    }
}
