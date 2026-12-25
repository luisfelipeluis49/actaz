//! Open deadlines counted with the calendar of another comarca than the one the case has now (#519). Like
//! [`super::criminal_recount`], it changes nothing: the case page shows both dates and a person corrects each deadline.

use laravel::time::civil::Date;

use crate::models::deadline::{calendar_for, request_for};
use crate::models::{Deadline, LegalCase};
use crate::support::deadlines::{CourtRef, DeadlineRequest};

pub struct CountedElsewhere {
    pub deadline: Deadline,
    pub counted_with: CourtRef,
    /// The fatal date of the same facts with the calendar of `place`.
    pub fatal_date: Date,
}

/// The nearest fatal date first. Only those whose date changes with the place, in the same tribunal: a deadline that is
/// filed, or whose date came from a decision, is left out.
pub async fn counted_elsewhere(legal_case: &LegalCase, place: &CourtRef) -> laravel::Result<Vec<CountedElsewhere>> {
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
            && let Some(other) = with_place(deadline, place).await?
        {
            found.push(other);
        }
    }
    Ok(found)
}

/// Both counts run now, so that only the place makes the difference and not a newer rule or calendar.
async fn with_place(deadline: Deadline, place: &CourtRef) -> laravel::Result<Option<CountedElsewhere>> {
    let Some(mut request) = request_for(&deadline) else {
        return Ok(None);
    };
    if !request.court.same_tribunal(place) || request.court.unit == place.unit {
        return Ok(None);
    }
    let before = fatal_date(deadline.firm_id, &request).await?;
    let counted_with = std::mem::replace(&mut request.court, place.clone());
    let fatal_date = match (before, fatal_date(deadline.firm_id, &request).await?) {
        (Some(before), Some(now)) if before != now => now,
        _ => return Ok(None),
    };
    Ok(Some(CountedElsewhere {
        deadline,
        counted_with,
        fatal_date,
    }))
}

async fn fatal_date(firm_id: i64, request: &DeadlineRequest) -> laravel::Result<Option<Date>> {
    let calendar = calendar_for(firm_id, request).await?;
    Ok(calendar.calculate(request).ok().map(|counted| counted.fatal_date))
}
