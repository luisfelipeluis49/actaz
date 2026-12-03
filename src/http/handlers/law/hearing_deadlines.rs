//! Deadlines counted backwards from a hearing (Arts. 334 §5º, 455 §1º and 477 caput and §4º CPC; #103, F4).
//!
//! Always an explicit user action: the rule fixes the length and the citation, the hearing gives the event date (its
//! local day in the court's time zone) and the engine counts back through `create_deadline_for_case`
//! (`TriggerKind::BackwardFromEvent`). Nothing here does date math (AGENTS.md rule 5).

use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::validation::ValidatesRequest;
use serde_json::json;

use super::court_events::{field_error, find_visible_case, may_manage};
use super::hearings::find_for_user;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::court::time_zone_for;
use crate::models::deadline::{NewDeadline, court_for, create_deadline_for_case};
use crate::models::hearing::HearingDeadlineRule;
use crate::models::{DeadlinePolicy, FirmUser, HearingPolicy, User, record_activity};
use crate::support::deadlines::{CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind};

#[laravel::input]
pub struct HearingDeadlineForm {
    #[validate(
        required.message("Selecione o prazo a criar."),
        one_of("art_334_5", "art_477_caput", "art_477_4", "art_455_1").message("Selecione um prazo válido.")
    )]
    pub rule: String,
    #[validate(
        required.message("Informe o título do prazo."),
        max_length(200).message("Use no máximo :max caracteres.")
    )]
    pub title: String,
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

impl ValidatesRequest for HearingDeadlineForm {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        may_manage(request).await
    }
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(hearing_id): Params<i64>,
    Valid(form): Valid<HearingDeadlineForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let hearing = find_for_user(&user, ctx.firm.id, hearing_id).await?;
    user.authorize(HearingPolicy::update, &hearing).await?;
    user.authorize(DeadlinePolicy::create, ctx.firm.id).await?;
    let legal_case = find_visible_case(&user, ctx.firm.id, hearing.legal_case_id).await?;

    let rule =
        HearingDeadlineRule::parse(&form.rule).ok_or_else(|| field_error("rule", "Selecione um prazo válido."))?;
    if rule.hearing_type() != hearing.hearing_type {
        return Err(field_error(
            "rule",
            "Este prazo não se aplica a este tipo de audiência.",
        ));
    }
    if hearing.status == "cancelled" {
        return Err(field_error(
            "rule",
            "A audiência foi cancelada: não há prazo a contar dela.",
        ));
    }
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

    let court = court_for(explicit_court, &legal_case);
    // The hearing's day where the court sits (CPC Art. 213 parágrafo único; #103, G1), not its UTC date.
    let zone = time_zone_for(&court).await?;
    let event_date = hearing.starts_at.in_tz(&zone)?.date();

    let request = DeadlineRequest {
        kind: DeadlineKind::Procedural,
        trigger_kind: TriggerKind::BackwardFromEvent,
        trigger_date: event_date,
        length: rule.length(),
        unit: LengthUnit::BusinessDays,
        doubled_reason: None,
        substantive_nature: None,
        court,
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
        "hearing.deadline_created",
        Some("Hearing"),
        Some(hearing.id),
        json!({
            "legal_case_id": legal_case.id,
            "deadline_id": deadline.id,
            "rule": rule.code(),
            "legal_basis": rule.legal_basis(),
        }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Prazo da audiência cadastrado."))
}

/// The deadline title always carries the statute it comes from.
fn cited_title(title: &str, rule: HearingDeadlineRule) -> String {
    let title = title.trim();
    if title.contains(rule.legal_basis()) {
        title.to_string()
    } else {
        format!("{title} ({})", rule.legal_basis())
    }
}
