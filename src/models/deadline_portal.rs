//! The portal date of an act that already has a deadline by the gazette (#103 F3, #519). The Domicílio (#82) brings it.

use laravel::db;
use laravel::model::update;
use laravel::time::civil;
use serde_json::json;

use crate::models::deadline::{calendar_for, kind_of, request_for};
use crate::models::deadline_change::{DeadlineChange, DeadlineChangeKind};
use crate::models::deadline_kind_check::warn_counted_again;
use crate::models::{Deadline, record_activity};
use crate::support::deadlines::{AlternateTrigger, Calculation};

/// What a portal date did to the deadline of the same act.
pub enum PortalDate {
    /// Counted again with both channels: the earlier fatal date is adopted, so it stays or moves earlier.
    Applied(Deadline),
    /// Its dates stay as they are and a person must check them (#519): set by hand, already filed, or the count now
    /// gives a later date than the one in force. With the fatal date of both channels, when the engine can count.
    Kept(Deadline, Option<civil::Date>),
    /// Closed, with a portal date already, from before the engine, or the engine refuses the pair (the primary trigger
    /// is not a gazette one). Nothing changed.
    NotApplicable,
}

/// Adds the portal intimation of the same act to an open DJEN deadline (#103 F3, filled by the Domicílio, #82). It reads
/// the deadline again under a lock, so a deadline filed, cancelled or dated by someone else meanwhile is not moved.
pub async fn add_alternate_trigger(
    seen: &Deadline,
    alternate: AlternateTrigger,
    actor_id: Option<i64>,
) -> laravel::Result<PortalDate> {
    db::transaction(async |_| {
        let deadline = Deadline::locked(seen.firm_id, seen.id).await?;
        if deadline.completed_at.is_some() || deadline.cancelled_at.is_some() {
            return Ok(PortalDate::NotApplicable);
        }
        let alternate = kind_of(&deadline).map_or(alternate, |kind| alternate.for_kind(kind));
        let calculation = alternate_recalculation(&deadline, alternate).await?;
        // The date in force may be earlier than any count, such as after a refused calendar proposal. Only a person
        // moves a deadline later.
        let later = calculation.as_ref().is_some_and(|counted| {
            (counted.fatal_date, counted.soft_date) > (deadline.fatal_deadline, deadline.soft_deadline)
        });
        if later || deadline.hand_basis.is_some() || deadline.change_refusal().is_some() {
            let counted = calculation.map(|counted| counted.fatal_date);
            let deadline = keep_portal_fact(deadline, alternate, counted.is_some(), actor_id).await?;
            return Ok(PortalDate::Kept(deadline, counted));
        }
        match calculation {
            Some(calculation) => apply_alternate_trigger(deadline, alternate, &calculation, actor_id)
                .await
                .map(PortalDate::Applied),
            None => Ok(PortalDate::NotApplicable),
        }
    })
    .await
}

async fn apply_alternate_trigger(
    mut deadline: Deadline,
    alternate: AlternateTrigger,
    calculation: &Calculation,
    actor_id: Option<i64>,
) -> laravel::Result<Deadline> {
    let before = deadline.clone();
    update!(deadline {
        fatal_deadline: calculation.fatal_date,
        soft_deadline: calculation.soft_date,
        publication_date: calculation.publication_date.or(deadline.publication_date),
        alternate_trigger_kind: Some(alternate.kind),
        alternate_trigger_date: Some(alternate.date),
        calculation: Some(serde_json::to_value(calculation)?),
    })
    .await?;
    DeadlineChange::record(DeadlineChangeKind::PortalAdded, &before, &deadline, actor_id, None).await?;

    record_activity(
        Some(deadline.firm_id),
        actor_id,
        "deadline.alternate_trigger_added",
        Some("deadline"),
        Some(deadline.id),
        json!({
            "legal_case_id": deadline.legal_case_id,
            "previous_fatal_deadline": before.fatal_deadline,
            "fatal_deadline": deadline.fatal_deadline,
            "rule_version": calculation.rule_version,
        }),
    )
    .await?;

    Ok(deadline)
}

/// Stores the portal date as a fact, without a change of the dates in force: whoever counts this deadline again later
/// counts both channels. A pair the engine refuses is not stored, or no later count would work.
async fn keep_portal_fact(
    mut deadline: Deadline,
    alternate: AlternateTrigger,
    countable: bool,
    actor_id: Option<i64>,
) -> laravel::Result<Deadline> {
    if countable {
        let before = deadline.clone();
        update!(deadline {
            alternate_trigger_kind: Some(alternate.kind),
            alternate_trigger_date: Some(alternate.date),
        })
        .await?;
        DeadlineChange::record(DeadlineChangeKind::PortalAdded, &before, &deadline, actor_id, None).await?;
    }
    record_activity(
        Some(deadline.firm_id),
        actor_id,
        "deadline.alternate_trigger_kept_out",
        Some("deadline"),
        Some(deadline.id),
        json!({ "legal_case_id": deadline.legal_case_id, "fatal_deadline": deadline.fatal_deadline }),
    )
    .await?;
    Ok(deadline)
}

/// The engine's calculation with the portal trigger added; `None` when there is a portal date already or the engine
/// refuses the pair.
async fn alternate_recalculation(
    deadline: &Deadline,
    alternate: AlternateTrigger,
) -> laravel::Result<Option<Calculation>> {
    if deadline.alternate_trigger_kind.is_some() {
        return Ok(None);
    }
    let Some(mut request) = request_for(deadline) else {
        return Ok(None);
    };
    request.alternate_trigger = Some(alternate);
    let calendar = calendar_for(deadline.firm_id, &request).await?;
    let Ok(mut calculation) = calendar.calculate(&request) else {
        return Ok(None);
    };
    warn_counted_again(&mut calculation, &request, deadline).await?;
    Ok(Some(calculation))
}
