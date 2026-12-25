//! "Corrigir prazo" (#519): the form of "Novo prazo" with the stored facts, a new count, and the reason.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil;
use serde::Serialize;

use crate::http::handlers::deadlines::{CaseOption, StoreDeadlineInput, deadline_request};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::case_court::{new_answer, place_of};
use crate::models::court::{CourtOption, court_options};
use crate::models::deadline_workflow::{find_visible, invalid};
use crate::models::sealed_case_view::SURFACE_DEADLINE;
use crate::models::{Deadline, DeadlinePolicy, LegalCase, SealedCaseView, User};
use crate::services::case_calendar::remember_place;
use crate::services::deadline_changes::{Correction, Seen, correct};
use crate::services::deadline_creation::recess_answered;
use crate::support::deadlines::{
    CourtRef, DoubledReason, LengthUnit, RecessRule, STF_SEGMENT, SubstantiveNature, TriggerKind,
};

#[laravel::input]
#[validate(authenticated)]
pub struct ChangeReasonInput {
    /// The deadline's revision when the form was opened; one that someone else changed in the meantime is refused.
    #[validate(
        required.message("Recarregue a página e tente de novo."),
        max_length(64).message("Recarregue a página e tente de novo.")
    )]
    pub seen_revision: String,
    #[validate(
        required.message("Informe o motivo da alteração."),
        min_length(5).message("Descreva o motivo com pelo menos :min caracteres."),
        max_length(1000).message("Use no máximo :max caracteres.")
    )]
    pub reason: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmedDateInput {
    /// The new fatal date shown in the preview.
    #[validate(required.message("Confira o novo prazo fatal calculado antes de salvar."))]
    pub confirmed_fatal_deadline: civil::Date,
}

/// The stored facts, as the form holds them. A deadline from before the engine may lack some.
#[derive(Serialize)]
struct Facts {
    title: String,
    kind: String,
    trigger_kind: Option<TriggerKind>,
    trigger_date: Option<civil::Date>,
    length: Option<i32>,
    unit: Option<LengthUnit>,
    doubled_reason: Option<DoubledReason>,
    substantive_nature: Option<SubstantiveNature>,
    /// Empty when it is the court of the case number.
    court_ref: Option<String>,
    soft_offset_days: i32,
    alternate_trigger_kind: Option<TriggerKind>,
    alternate_trigger_date: Option<civil::Date>,
    recess_rule: Option<RecessRule>,
    personal_intimation: bool,
}

#[derive(Serialize)]
struct Current {
    id: i64,
    fatal_deadline: civil::Date,
    soft_deadline: civil::Date,
    set_by_hand: bool,
    revision: String,
}

/// How a list opens the form (#519). `contagem=penal`: with the criminal count already chosen. `calendario=processo`:
/// with the court calendar the case has now, in place of the stored one.
#[laravel::query]
pub struct CorrectionQuery {
    pub contagem: Option<String>,
    pub calendario: Option<String>,
}

pub async fn edit(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
    Query(query): Query<CorrectionQuery>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (deadline, legal_case) = find_visible(&user, ctx.firm.id, deadline_id).await?;
    user.authorize(DeadlinePolicy::change, &deadline).await?;
    SealedCaseView::record(user.id, &legal_case, SURFACE_DEADLINE).await?;

    let case = case_option(&legal_case).await?;
    let mut facts = facts(&deadline, case.court_ref.as_deref());
    match query.calendario.as_deref() {
        Some("processo") => facts.court_ref = None,
        Some("tribunal") => facts.court_ref = bare_court(&deadline),
        _ => {}
    }
    Ok(inertia::render(
        "Erp/Law/Deadlines/Correct",
        props! {
            firm => ctx.firm,
            current => Current {
                id: deadline.id,
                fatal_deadline: deadline.fatal_deadline,
                soft_deadline: deadline.soft_deadline,
                set_by_hand: deadline.hand_basis.is_some(),
                revision: deadline.revision(),
            },
            refusal => deadline.change_refusal(),
            criminal_count => query.contagem.as_deref() == Some("penal"),
            facts => facts,
            courts => with_stored_court(court_options().await?, &deadline),
            legal_case => case,
        },
    )
    .without_ssr())
}

/// The court the deadline has now, without a comarca: where an act of a câmara counts.
fn bare_court(deadline: &Deadline) -> Option<String> {
    let court = deadline.court_ref.as_deref().and_then(CourtRef::parse)?;
    CourtRef { unit: None, ..court }.code()
}

async fn case_option(legal_case: &LegalCase) -> laravel::Result<CaseOption> {
    let text = legal_case.text();
    let place = place_of(legal_case).await?;
    Ok(CaseOption {
        id: legal_case.id,
        title: text.title,
        case_number: text.case_number,
        court_ref: place.court.code(),
        criminal: legal_case.is_criminal(),
        asks_place: place.asks_place,
        status: legal_case.status.clone(),
    })
}

fn facts(deadline: &Deadline, own_court: Option<&str>) -> Facts {
    let court = deadline.court_ref.as_deref().and_then(CourtRef::parse);
    let portal = deadline.trigger_kind.is_some_and(TriggerKind::is_portal) || deadline.alternate_trigger_kind.is_some();
    Facts {
        title: deadline.title.clone(),
        kind: deadline.kind.clone(),
        trigger_kind: deadline.trigger_kind,
        trigger_date: deadline.trigger_date,
        length: deadline.length,
        unit: deadline.unit,
        doubled_reason: deadline.doubled_reason,
        substantive_nature: deadline.substantive_nature,
        court_ref: deadline
            .court_ref
            .clone()
            .filter(|code| Some(code.as_str()) != own_court),
        soft_offset_days: deadline.soft_offset_days,
        alternate_trigger_kind: deadline.alternate_trigger_kind,
        alternate_trigger_date: deadline.alternate_trigger_date,
        recess_rule: deadline.recess_rule,
        // The STF refuses a portal trigger without the prerogative, so a stored one was declared (#104, H2).
        personal_intimation: portal && court.is_some_and(|c| c.segment == Some(STF_SEGMENT)),
    }
}

/// The stored court stays on offer when it is no longer in the list, or saving would change it without a word.
fn with_stored_court(mut courts: Vec<CourtOption>, deadline: &Deadline) -> Vec<CourtOption> {
    if let Some(code) = &deadline.court_ref
        && !courts.iter().any(|court| &court.code == code)
    {
        courts.push(CourtOption {
            court_id: 0,
            court_unit_id: None,
            code: code.clone(),
            label: code.clone(),
            segment: 0,
        });
    }
    courts
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (deadline, legal_case) = find_visible(&user, ctx.firm.id, deadline_id).await?;
    user.authorize(DeadlinePolicy::change, &deadline).await?;
    let input = request.validate::<StoreDeadlineInput>().await?;
    let confirmed = request.validate::<ConfirmedDateInput>().await?;
    let change = request.validate::<ChangeReasonInput>().await?;
    same_case(&input, &legal_case)?;

    let place = new_answer(&legal_case, input.case_place.as_deref(), input.court_ref.as_deref()).await?;
    let request = deadline_request(&input, &legal_case).await?;
    recess_answered(ctx.firm.id, &request).await?;
    let correction = Correction {
        request,
        title: input.title.trim().to_string(),
        confirmed_fatal_deadline: confirmed.confirmed_fatal_deadline,
    };
    let seen = Seen {
        deadline_id: deadline.id,
        revision: change.seen_revision,
    };
    let deadline = Box::pin(correct(&legal_case, &user, seen, correction, change.reason.trim())).await?;
    if let Some(place) = place {
        remember_place(&legal_case, &place, user.id).await?;
    }

    Ok(Redirect::to(format!("/erp/juridico/prazos/{}", deadline.id)).with("status", "Prazo corrigido."))
}

/// A deadline never moves to another case: its proofs, publication and history belong to this one.
fn same_case(input: &StoreDeadlineInput, legal_case: &LegalCase) -> laravel::Result<()> {
    if input.legal_case_id == legal_case.id {
        return Ok(());
    }
    Err(invalid(
        "legal_case_id",
        "Um prazo não muda de processo: cancele este e cadastre outro no processo certo.",
    ))
}
