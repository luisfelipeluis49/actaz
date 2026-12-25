//! Deadlines counted backwards from a hearing (Arts. 334 §5º, 455 §1º and 477 caput and §4º CPC; #103, F4).
//!
//! Always an explicit user action: the rule fixes the length and the citation, the hearing gives the event date (its
//! local day in the court's time zone) and the engine counts back through `create_deadline_for_case`
//! (`TriggerKind::BackwardFromEvent`). Nothing here does date math (AGENTS.md rule 5).

use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::validation::ValidatesRequest;
use serde_json::json;

use super::court_events::{explicit_court_ref, field_error, find_visible_case, may_manage};
use super::hearings::find_for_user;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::case_court::court_for;
use crate::models::court::time_zone_for;
use crate::models::deadline::NewDeadline;
use crate::models::hearing::HearingDeadlineRule;
use crate::models::{DeadlinePolicy, Hearing, HearingPolicy, LegalCase, User, record_activity};
use crate::services::deadline_creation::create_assigned;
use crate::support::deadlines::{DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind};

#[laravel::input]
pub struct HearingDeadlineForm {
    #[validate(
        required.message("Selecione o prazo a criar."),
        one_of(["art_334_5", "art_477_caput", "art_477_4", "art_455_1"]).message("Selecione um prazo válido.")
    )]
    pub rule: String,
    #[validate(
        required.message("Informe o título do prazo."),
        max_length(200).message("Use no máximo :max caracteres.")
    )]
    pub title: String,
    pub assignee_id: Option<i64>,
    #[serde(default)]
    pub add_to_team: bool,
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
    let (firm_id, hearing, legal_case) = authorized_hearing(&user, hearing_id).await?;
    refuse_criminal_case(&legal_case)?;
    let rule = validated_rule(&form, &hearing)?;
    let explicit_court = explicit_court_ref(form.court_ref.as_deref())?;

    let request = deadline_request(&form, rule, &hearing, &legal_case, explicit_court).await?;
    let new_deadline = NewDeadline {
        title: cited_title(&form.title, rule),
        assignee_id: form.assignee_id,
        request,
    };
    let deadline = create_assigned(&legal_case, &user, new_deadline, form.add_to_team).await?;

    let details = json!({
        "legal_case_id": legal_case.id,
        "deadline_id": deadline.id,
        "rule": rule.code(),
        "legal_basis": rule.legal_basis(),
    });
    let (firm_id, user_id) = (Some(firm_id), Some(user.id));
    record_activity(
        firm_id,
        user_id,
        "hearing.deadline_created",
        Some("Hearing"),
        Some(hearing.id),
        details,
    )
    .await?;

    Ok(Redirect::back().with("status", "Prazo da audiência cadastrado."))
}

/// Counts back from the hearing's day where the court sits (CPC Art. 213 parágrafo único; #103, G1), not its UTC date.
async fn deadline_request(
    form: &HearingDeadlineForm,
    rule: HearingDeadlineRule,
    hearing: &Hearing,
    legal_case: &LegalCase,
    explicit_court: Option<&str>,
) -> laravel::Result<DeadlineRequest> {
    let court = court_for(explicit_court, legal_case).await?;
    let zone = time_zone_for(&court).await?;
    Ok(DeadlineRequest {
        kind: DeadlineKind::Procedural,
        trigger_kind: TriggerKind::BackwardFromEvent,
        trigger_date: hearing.starts_at.in_tz(&zone)?.date(),
        length: rule.length(),
        unit: LengthUnit::BusinessDays,
        doubled_reason: None,
        substantive_nature: None,
        court,
        soft_offset_days: form.soft_offset_days,
        alternate_trigger: None,
        recess: None,
    })
}

/// The hearing and its case, for a user who may update the hearing and create deadlines.
async fn authorized_hearing(user: &User, hearing_id: i64) -> laravel::Result<(i64, Hearing, LegalCase)> {
    let ctx = FirmContext::resolve_for_user(user).await?;
    let hearing = find_for_user(user, ctx.firm.id, hearing_id).await?;
    user.authorize(HearingPolicy::update, &hearing).await?;
    user.authorize(DeadlinePolicy::create, ctx.firm.id).await?;
    let legal_case = find_visible_case(user, ctx.firm.id, hearing.legal_case_id).await?;
    Ok((ctx.firm.id, hearing, legal_case))
}

fn validated_rule(form: &HearingDeadlineForm, hearing: &Hearing) -> laravel::Result<HearingDeadlineRule> {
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
    Ok(rule)
}

/// These deadlines are counted by the CPC. In a criminal case ActaZ does not create one: the person chooses the kind of
/// count in "Novo prazo" (#519).
pub(super) fn refuse_criminal_case(legal_case: &LegalCase) -> laravel::Result<()> {
    if !legal_case.is_criminal() {
        return Ok(());
    }
    Err(field_error(
        "rule",
        "Este processo é da área penal, e este prazo segue a contagem do CPC. Cadastre-o em “Novo prazo” e escolha o \
         tipo de prazo.",
    ))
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
