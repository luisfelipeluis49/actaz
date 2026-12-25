//! The comarca whose holidays the deadlines of a case count (#519): shown on the case page, where a person can change it or
//! take the answer away. Open deadlines counted with another place are listed there; none of them changes alone.

use super::*;
use crate::models::DeadlinePolicy;
use crate::models::case_court::{CasePlace, CourtDirectory, runs_in_the_comarca};
use crate::models::court::{CourtOption, unit_choices};
use crate::services::case_calendar;
use crate::services::place_recount::{ActPlace, CountedElsewhere, counted_elsewhere};

/// `None` on the page when the court has no places of its own: then there is nothing to choose.
#[derive(Serialize)]
pub struct CalendarPlace {
    /// What the form sends to keep things as they are: the unit, or the bare court.
    code: Option<String>,
    /// The comarca or unit, `None` when none is known.
    name: Option<String>,
    /// A person chose it; otherwise it is the comarca written on the case.
    answered: bool,
    asks_place: bool,
    /// On appeal it is not, and no comarca counts.
    in_comarca: bool,
    can_change: bool,
    court: Option<String>,
    units: Vec<CourtOption>,
    counted_elsewhere: Vec<OtherPlaceRow>,
}

#[derive(Serialize)]
struct OtherPlaceRow {
    id: i64,
    title: String,
    fatal_deadline: civil::Date,
    /// The place it was counted with, `None` for the bare court.
    counted_with: Option<String>,
    /// With the right calendar; `None` when nobody knows that a later date would be right.
    fatal_date: Option<civil::Date>,
    act_place: ActPlace,
    can_correct: bool,
}

pub(super) async fn section(user: &User, legal_case: &LegalCase) -> laravel::Result<Option<CalendarPlace>> {
    let directory = CourtDirectory::load().await?;
    let CasePlace { court, asks_place } = directory.place_of(legal_case);
    let choices = unit_choices(&court).await?;
    if choices.units.is_empty() {
        return Ok(None);
    }
    let can_change = LegalCasePolicy::update(user, legal_case).await;
    let answered = !asks_place && legal_case.calendar_ref.is_some() && legal_case.calendar_ref == court.code();
    let mut rows = Vec::new();
    for found in counted_elsewhere(&directory, legal_case, &court).await? {
        rows.push(row(user, &directory, found).await);
    }
    Ok(Some(CalendarPlace {
        code: court.code(),
        name: directory.unit_name(&court).map(ToString::to_string),
        answered,
        asks_place,
        in_comarca: runs_in_the_comarca(legal_case),
        can_change,
        court: choices.court,
        units: if can_change { choices.units } else { Vec::new() },
        counted_elsewhere: rows,
    }))
}

async fn row(user: &User, directory: &CourtDirectory, found: CountedElsewhere) -> OtherPlaceRow {
    OtherPlaceRow {
        can_correct: DeadlinePolicy::change(user, &found.deadline).await,
        id: found.deadline.id,
        title: found.deadline.title,
        fatal_deadline: found.deadline.fatal_deadline,
        counted_with: directory.unit_name(&found.counted_with).map(ToString::to_string),
        fatal_date: found.fatal_date,
        act_place: found.act_place,
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct CalendarPlaceInput {
    /// A unit of the court of the case, or the bare court for a place that is not listed. Empty takes the answer away.
    #[validate(max_length(40).message("Use no máximo :max caracteres."))]
    pub case_place: Option<String>,
}

pub async fn update_calendar_place(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<CalendarPlaceInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;
    case_calendar::answer(&legal_case, input.case_place.as_deref(), user.id).await?;
    Ok(Redirect::to(show_path(legal_case.id)).with("status", "Calendário dos prazos atualizado."))
}
