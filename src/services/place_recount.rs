//! Open deadlines counted with another calendar than the one of the place where their act was done (#519). Like
//! [`super::criminal_recount`], it changes nothing: the case page shows both dates and a person corrects each deadline.
//!
//! The comarca of the case is not always right: a câmara sits at the seat of the tribunal, and a carta precatória runs in
//! another comarca. Their holidays are others, so the date of the comarca would be too late there.

use laravel::time::civil::Date;
use serde::Serialize;

use crate::models::case_court::CourtDirectory;
use crate::models::deadline::{calendar_for, request_for};
use crate::models::deadline_acts::acts_of;
use crate::models::{Deadline, LegalCase};
use crate::support::deadlines::{CourtRef, DeadlineRequest};

/// Whose calendar an act has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActPlace {
    /// The place of the case.
    Case,
    /// The tribunal, without the holidays of a comarca.
    Tribunal,
    /// Nobody wrote which organ did it.
    Unknown,
}

pub struct CountedElsewhere {
    pub deadline: Deadline,
    pub counted_with: CourtRef,
    pub act_place: ActPlace,
    /// The fatal date of the same facts with the right calendar. `None` when it would be later and nobody knows that the
    /// calendar is the right one.
    pub fatal_date: Option<Date>,
}

/// The nearest fatal date first. Only those whose date changes with the place, in the same tribunal: a deadline that is
/// filed, or whose date came from a decision, is left out.
pub async fn counted_elsewhere(
    courts: &CourtDirectory,
    legal_case: &LegalCase,
    place: &CourtRef,
) -> laravel::Result<Vec<CountedElsewhere>> {
    let deadlines = Deadline::query()
        .filter(Deadline::firm_id.eq(legal_case.firm_id) & Deadline::legal_case_id.eq(legal_case.id))
        .filter(Deadline::completed_at.is_null() & Deadline::cancelled_at.is_null() & Deadline::hand_basis.is_null())
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .get()
        .await?;
    let mut found = Vec::new();
    for deadline in deadlines {
        if deadline.change_refusal().is_none()
            && let Some(other) = with_right_place(courts, deadline, place).await?
        {
            found.push(other);
        }
    }
    Ok(found)
}

/// Both counts run now, so that only the place makes the difference and not a newer rule or calendar.
async fn with_right_place(
    courts: &CourtDirectory,
    deadline: Deadline,
    place: &CourtRef,
) -> laravel::Result<Option<CountedElsewhere>> {
    let Some(mut request) = request_for(&deadline).filter(|request| request.court.same_tribunal(place)) else {
        return Ok(None);
    };
    let (act_place, court) = place_of_acts(courts, &deadline, &request.court, place).await?;
    if request.court.unit == court.unit {
        return Ok(None);
    }
    let before = fatal_date(deadline.firm_id, &request).await?;
    let counted_with = std::mem::replace(&mut request.court, court);
    let (Some(before), Some(now)) = (before, fatal_date(deadline.firm_id, &request).await?) else {
        return Ok(None);
    };
    Ok((before != now).then_some(CountedElsewhere {
        deadline,
        counted_with,
        act_place,
        fatal_date: Some(now).filter(|now| act_place != ActPlace::Unknown || *now < before),
    }))
}

/// The court whose calendar rules the acts behind a deadline: the place of the case only when all of them come from there.
/// A comarca that somebody chose for a deadline without a known organ is compared with the place of the case.
async fn place_of_acts(
    courts: &CourtDirectory,
    deadline: &Deadline,
    stored: &CourtRef,
    place: &CourtRef,
) -> laravel::Result<(ActPlace, CourtRef)> {
    let acts = acts_of(deadline.firm_id, deadline.id).await?;
    let organs: Vec<&str> = acts.iter().filter_map(|act| act.organ.as_deref()).collect();
    if !organs.is_empty() && organs.iter().all(|organ| courts.names_unit(stored, organ)) {
        return Ok((ActPlace::Case, stored.clone()));
    }
    let right = organs.iter().map(|organ| courts.place_of_act(place, Some(organ)));
    if let Some(bare) = right.into_iter().find(|court| court.unit != place.unit) {
        return Ok((ActPlace::Tribunal, bare));
    }
    let known = !organs.is_empty() && organs.len() == acts.len();
    let act_place = if known || stored.unit.is_some() {
        ActPlace::Case
    } else {
        ActPlace::Unknown
    };
    Ok((act_place, place.clone()))
}

async fn fatal_date(firm_id: i64, request: &DeadlineRequest) -> laravel::Result<Option<Date>> {
    let calendar = calendar_for(firm_id, request).await?;
    Ok(calendar.calculate(request).ok().map(|counted| counted.fatal_date))
}
