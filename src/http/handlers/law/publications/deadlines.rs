//! Creating a deadline from a publication, through the #24 engine (`create_deadline_for_case`).
//!
//! The court is the one of the case number; the lawyer may add its comarca or unit (#430).
//!
//! The trigger is the publication's availability date (`TriggerKind::Availability`): the engine derives the
//! publication date and the start day (CPC Art. 224 §§2º-3º; Lei 11.419/2006 Art. 4º §§3º-4º). The user confirms
//! the length and the other fields; ActaZ never creates a fatal date on its own.

use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;

use super::{find_visible_case, find_visible_publication};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::case_court::{CourtDirectory, UnreadableCourt, place_of};
use crate::models::court::{UnitChoices, choose_unit, unit_choices, unit_named};
use crate::models::deadline::NewDeadline;
use crate::models::deadline_acts::Act;
use crate::models::publication::STATUS_PROCESSED;
use crate::models::{Deadline, DeadlinePolicy, LegalCase, Publication, PublicationPolicy, User, record_activity};
use crate::services::case_calendar::remember_place;
use crate::services::deadline_creation::{create_assigned, recess_answered};
use crate::services::publications::import::SUBJECT_TYPE;
use crate::services::publications::inbox::show_path;
use crate::services::publications::moved_deadlines::{link_deadline, tell_left_behind};
use crate::support::deadlines::{
    CourtRef, DeadlineKind, DeadlineRequest, DoubledReason, LengthUnit, RecessRule, TriggerKind,
};

/// Shown on the page of a deadline whose publication left the case while it was being saved. It names no case.
const MOVED_MEANWHILE: &str = "Enquanto você salvava, a publicação foi movida para outro processo. O prazo ficou no \
                               processo anterior: confira.";

#[laravel::input]
#[validate(authenticated)]
pub struct PublicationDeadlineInput {
    #[validate(
        required.message("Informe o título do prazo."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub title: String,
    #[validate(required.message("Selecione o tipo de prazo."))]
    pub kind: DeadlineKind,
    #[validate(
        required.message("Informe a duração do prazo."),
        min_value(1).message("A duração deve ser de pelo menos 1."),
        max_value(3650).message("A duração deve ser de no máximo 3650.")
    )]
    pub length: u32,
    #[validate(required.message("Selecione a unidade."))]
    pub unit: LengthUnit,
    pub doubled_reason: Option<DoubledReason>,
    /// Criminal deadlines only (#519): whether an exception of CPP Art. 798-A applies.
    pub recess_rule: Option<RecessRule>,
    /// The comarca or unit of the case's court (`J.TR/unit`, #430). Empty means none.
    #[validate(max_length(40).message("Use no máximo :max caracteres."))]
    pub court_ref: Option<String>,
    /// The chosen unit is also where the case runs, for its next deadlines (#519).
    #[serde(default)]
    pub remember_place: bool,
    pub assignee_id: Option<i64>,
    #[serde(default)]
    pub add_to_team: bool,
    #[validate(
        required.message("Informe a antecedência do prazo interno."),
        min_value(0).message("A antecedência não pode ser negativa."),
        max_value(30).message("A antecedência deve ser de no máximo 30 dias úteis.")
    )]
    pub soft_offset_days: u32,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<PublicationDeadlineInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let publication = find_visible_publication(&user, ctx.firm.id, id).await?;
    user.authorize(PublicationPolicy::manage, &publication).await?;
    user.authorize(DeadlinePolicy::create, ctx.firm.id).await?;

    let case_id = linkable_case_id(&publication)?;
    let legal_case = find_visible_case(user.id, ctx.firm.id, case_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let request = deadline_request(&input, &publication, &legal_case).await?;
    recess_answered(ctx.firm.id, &request).await?;
    let court = request.court.clone();
    let new_deadline = NewDeadline {
        title: input.title,
        assignee_id: input.assignee_id,
        request,
        acts: vec![Act::of_publication(&publication)],
    };
    let deadline = create_assigned(&legal_case, &user, new_deadline, input.add_to_team).await?;
    // The unit chosen here becomes the answer for the whole case only when the person says so (#519).
    if input.remember_place && court.unit.is_some() {
        remember_place(&legal_case, &court, user.id).await?;
    }
    let moved = link_publication(user.id, &publication, &deadline).await?;

    log_created(ctx.firm.id, user.id, publication.id, &deadline).await?;

    answer(user.id, publication.id, &deadline, moved).await
}

async fn log_created(firm_id: i64, user_id: i64, publication_id: i64, deadline: &Deadline) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(user_id),
        "publication.deadline_created",
        Some(SUBJECT_TYPE),
        Some(publication_id),
        json!({ "deadline_id": deadline.id, "legal_case_id": deadline.legal_case_id }),
    )
    .await?;
    Ok(())
}

/// Links the new deadline. Says whether the publication went to another case after the form was read (#519): it then
/// stays in the inbox as the move left it.
async fn link_publication(user_id: i64, seen: &Publication, deadline: &Deadline) -> laravel::Result<bool> {
    db::transaction(async |_| {
        let (mut publication, moved) = link_deadline(seen, deadline, Some(user_id)).await?;
        if !moved {
            update!(publication {
                status: STATUS_PROCESSED
            })
            .await?;
        }
        Ok(moved)
    })
    .await
}

/// A deadline that stayed behind is answered on its own page: the publication may now be on a case that this person
/// does not see.
async fn answer(user_id: i64, publication_id: i64, deadline: &Deadline, moved: bool) -> laravel::Result<Redirect> {
    if !moved {
        let status = "Prazo cadastrado a partir da publicação.";
        return Ok(Redirect::to(show_path(publication_id)).with("status", status));
    }
    tell_left_behind(publication_id, std::slice::from_ref(deadline), Some(user_id)).await?;
    Ok(Redirect::to(format!("/erp/juridico/prazos/{}", deadline.id)).with("warning", MOVED_MEANWHILE))
}

/// The case a cancelled or unlinked publication cannot give a deadline for.
fn linkable_case_id(publication: &Publication) -> laravel::Result<i64> {
    if publication.is_cancelled() {
        return Err(invalid(
            "title",
            "A publicação foi cancelada na fonte; não é possível gerar prazo a partir dela.",
        ));
    }
    publication.legal_case_id.ok_or_else(|| {
        invalid(
            "legal_case_id",
            "Vincule a publicação a um processo antes de gerar o prazo.",
        )
    })
}

async fn deadline_request(
    input: &PublicationDeadlineInput,
    publication: &Publication,
    legal_case: &LegalCase,
) -> laravel::Result<DeadlineRequest> {
    let court = chosen_court(publication, legal_case, input.court_ref.as_deref()).await?;
    Ok(DeadlineRequest {
        kind: input.kind,
        trigger_kind: TriggerKind::Availability,
        trigger_date: publication.availability_date,
        length: input.length,
        unit: input.unit,
        doubled_reason: input.doubled_reason,
        // Publications create procedural deadlines in practice; a substantive one defaults to judicial (#98).
        substantive_nature: None,
        court,
        soft_offset_days: input.soft_offset_days,
        alternate_trigger: None,
        recess: input.recess_rule.filter(|_| input.kind == DeadlineKind::Criminal),
    })
}

/// The court that published: a superior court wins over the case number, which stays the one of the first instance
/// (#519). A publication that names no known court belongs to the court of the linked case.
async fn publication_court(
    publication: &Publication,
    legal_case: &LegalCase,
) -> laravel::Result<Result<CourtRef, UnreadableCourt>> {
    let courts = CourtDirectory::load().await?;
    // The unreadable number may name another court than the tribunal of the row, and the term would be counted wrong.
    let Ok(number) = publication.real_case_number() else {
        return Ok(Err(UnreadableCourt));
    };
    Ok(
        match courts.court_of_act(number.as_deref(), Some(&publication.tribunal)) {
            Some(court) => Ok(court),
            None => courts.place_to_count(legal_case).map(|place| place.court),
        },
    )
}

/// That court, with the unit the lawyer chose. Without one the bare court counts, also when the place of the case is
/// known: the form shows that place already chosen, so an empty field is an answer (#430, #519).
async fn chosen_court(
    publication: &Publication,
    legal_case: &LegalCase,
    chosen: Option<&str>,
) -> laravel::Result<CourtRef> {
    let court = publication_court(publication, legal_case).await??;
    let Some(code) = chosen.map(str::trim).filter(|code| !code.is_empty()) else {
        return Ok(CourtRef { unit: None, ..court });
    };
    choose_unit(&court, code).await?.ok_or_else(|| {
        invalid(
            "court_ref",
            "Escolha uma comarca ou unidade do tribunal deste processo.",
        )
    })
}

/// The unit filled in on the form, with the court organ it came from, so the lawyer can check it. Without an organ it
/// is the place of the case.
#[derive(Serialize)]
pub struct SuggestedUnit {
    pub code: String,
    pub organ: Option<String>,
}

#[derive(Default, Serialize)]
pub struct PublicationCourt {
    #[serde(flatten)]
    pub choices: UnitChoices,
    pub suggested: Option<SuggestedUnit>,
    /// Nobody said yet where the case runs, so the choice made here can be kept for it.
    pub asks_place: bool,
}

/// The court units of the "Gerar prazo" form, and the one the publication's organ names exactly (#430).
pub async fn court_choices(
    publication: &Publication,
    cases: &[LegalCase],
    can_create: bool,
) -> laravel::Result<PublicationCourt> {
    let linked = publication
        .legal_case_id
        .and_then(|id| cases.iter().find(|c| c.id == id));
    let Some(legal_case) = linked.filter(|_| can_create) else {
        return Ok(PublicationCourt::default());
    };
    // The page opens without the choice of a unit; the form refuses to count without a court.
    let Ok(court) = publication_court(publication, legal_case).await? else {
        return Ok(PublicationCourt::default());
    };
    let suggested = match unit_of_organ(&court, publication.court_unit.as_deref()).await? {
        Some(unit) => Some(unit),
        None => unit_of_case(&court, legal_case, publication.court_unit.as_deref()).await?,
    };
    let place = place_of(legal_case).await?;
    Ok(PublicationCourt {
        choices: unit_choices(&court).await?,
        suggested,
        asks_place: place.asks_place && place.court.same_tribunal(&court),
    })
}

async fn unit_of_organ(court: &CourtRef, organ: Option<&str>) -> laravel::Result<Option<SuggestedUnit>> {
    let Some(organ) = organ else { return Ok(None) };
    Ok(unit_named(court, organ).await?.map(|code| SuggestedUnit {
        code,
        organ: Some(organ.trim().to_string()),
    }))
}

/// The place of the case, when the publication comes from an organ of that place (#519).
async fn unit_of_case(
    court: &CourtRef,
    legal_case: &LegalCase,
    organ: Option<&str>,
) -> laravel::Result<Option<SuggestedUnit>> {
    let courts = CourtDirectory::load().await?;
    let place = courts.place_of_act(&courts.place_of(legal_case).court, organ);
    let known = place.unit.is_some() && place.same_tribunal(court);
    Ok(place
        .code()
        .filter(|_| known)
        .map(|code| SuggestedUnit { code, organ: None }))
}

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
