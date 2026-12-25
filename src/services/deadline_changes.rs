//! Correcting, re-dating and cancelling a deadline (#519, ADR 0097). Each change locks the deadline, checks that it is
//! the one the person saw, writes the new dates with their trail, keeps the old ones in `deadline_changes` and closes
//! what was proposed for the old dates. Handlers authorize the user (`DeadlinePolicy::change`) before they call these.

use laravel::db;
use laravel::model::update;
use laravel::time::{ToSpan, civil::Date};
use serde_json::json;

use crate::models::case_court::court_for;
use crate::models::deadline::{calculate_or_invalid, court_calendar, kind_name, kind_of, request_for};
use crate::models::deadline_kind_check::warn_kind_against_area;
use crate::models::deadline_review::supersede_pending;
use crate::models::deadline_workflow::{FIRM_TIMEZONE, invalid};
use crate::models::{
    Deadline, DeadlineChange, DeadlineChangeKind, LegalCase, PublicationReview, User, record_activity,
};
use crate::services::notifications::events::{notify_deadline_cancelled, notify_deadline_date_changed};
use crate::services::publications::reopening::reopen_for_cancelled;
use crate::support::deadlines::{
    Calculation, DeadlineError, DeadlineKind, DeadlineRequest, HandBasis, HandDate, TriggerKind, set_by_hand,
};

/// Days loaded before a date set by hand: enough for 30 business days back, over a recess and local holidays.
const HAND_MARGIN_DAYS: i64 = 150;

/// The deadline someone has on screen: which one, and [`Deadline::revision`] when the form was opened.
pub struct Seen {
    pub deadline_id: i64,
    pub revision: String,
}

/// New facts for the engine, and the fatal date the person saw in the preview.
pub struct Correction {
    pub title: String,
    pub request: DeadlineRequest,
    pub confirmed_fatal_deadline: Date,
}

/// Counts the deadline again from corrected facts. A date set by hand gives way to the count.
pub async fn correct(
    legal_case: &LegalCase,
    actor: &User,
    seen: Seen,
    correction: Correction,
    reason: &str,
) -> laravel::Result<Deadline> {
    let mut calculation = calculate_or_invalid(legal_case.firm_id, &correction.request).await?;
    warn_kind_against_area(&mut calculation, &correction.request, legal_case);
    if calculation.fatal_date != correction.confirmed_fatal_deadline {
        return Err(invalid(
            "confirmed_fatal_deadline",
            "O cálculo mudou desde a prévia. Confira o novo prazo fatal e salve de novo.",
        ));
    }
    let (before, deadline) = db::transaction(async |_| {
        let before = changeable(legal_case, seen).await?;
        let mut deadline = before.clone();
        Box::pin(apply_correction(&mut deadline, correction, &calculation)).await?;
        let kind = DeadlineChangeKind::Corrected;
        settle(kind, &before, &deadline, actor, reason).await?;
        Ok((before, deadline))
    })
    .await?;
    notify_deadline_date_changed(&before, &deadline, legal_case, actor.id).await?;
    Ok(deadline)
}

async fn apply_correction(
    deadline: &mut Deadline,
    correction: Correction,
    calculation: &Calculation,
) -> laravel::Result<()> {
    let request = correction.request;
    if is_unchanged(deadline, &correction.title, &request, calculation) {
        return Err(invalid(
            "workflow",
            "Nada mudou neste prazo: altere algum dado antes de salvar.",
        ));
    }
    let availability = (request.trigger_kind == TriggerKind::Availability).then_some(request.trigger_date);
    let nature = (request.kind == DeadlineKind::Substantive).then(|| request.substantive_nature.unwrap_or_default());
    update!(deadline {
        title: correction.title,
        kind: kind_name(request.kind),
        trigger_kind: Some(request.trigger_kind),
        trigger_date: Some(request.trigger_date),
        length: Some(i32::try_from(request.length).unwrap_or(i32::MAX)),
        unit: Some(request.unit),
        doubled_reason: request.doubled_reason,
        substantive_nature: nature,
        court_ref: request.court.code(),
        alternate_trigger_kind: request.alternate_trigger.map(|a| a.kind),
        alternate_trigger_date: request.alternate_trigger.map(|a| a.date),
        recess_rule: request.recess_answer(),
        soft_offset_days: i32::try_from(request.soft_offset_days).unwrap_or(0),
        availability_date: availability,
        publication_date: calculation.publication_date,
        fatal_deadline: calculation.fatal_date,
        soft_deadline: calculation.soft_date,
        hand_basis: None::<HandBasis>,
        calculation: Some(serde_json::to_value(calculation)?),
    })
    .await
}

fn is_unchanged(deadline: &Deadline, title: &str, request: &DeadlineRequest, calculation: &Calculation) -> bool {
    deadline.hand_basis.is_none()
        && deadline.title == title
        && deadline.fatal_deadline == calculation.fatal_date
        && deadline.soft_deadline == calculation.soft_date
        && request_for(deadline).as_ref() == Some(request)
}

/// Puts the date of a decision in the place of the counted one.
pub async fn set_date(
    legal_case: &LegalCase,
    actor: &User,
    seen: Seen,
    hand: HandDate,
    reason: &str,
) -> laravel::Result<Deadline> {
    let (before, deadline) = db::transaction(async |_| {
        let before = changeable(legal_case, seen).await?;
        let calculation = hand_calculation(&before, legal_case, hand).await?;
        let mut deadline = before.clone();
        update!(deadline {
            fatal_deadline: calculation.fatal_date,
            soft_deadline: calculation.soft_date,
            soft_offset_days: i32::try_from(hand.soft_offset_days).unwrap_or(0),
            hand_basis: Some(hand.basis),
            calculation: Some(serde_json::to_value(&calculation)?),
        })
        .await?;
        settle(DeadlineChangeKind::DateSet, &before, &deadline, actor, reason).await?;
        Ok((before, deadline))
    })
    .await?;
    notify_deadline_date_changed(&before, &deadline, legal_case, actor.id).await?;
    Ok(deadline)
}

/// The calculation a date set by hand would have, for the preview and for the change itself.
pub async fn hand_calculation(
    deadline: &Deadline,
    legal_case: &LegalCase,
    hand: HandDate,
) -> laravel::Result<Calculation> {
    hand_date_allowed(deadline, hand)?;
    let court = court_for(deadline.court_ref.as_deref(), legal_case).await?;
    let from = hand.fatal.checked_sub(HAND_MARGIN_DAYS.days()).unwrap_or(hand.fatal);
    let calendar = court_calendar(deadline.firm_id, &court, from).await?;
    let counted = deadline
        .calculation
        .clone()
        .and_then(|stored| serde_json::from_value::<Calculation>(stored).ok());
    let kind = kind_of(deadline).unwrap_or(DeadlineKind::Procedural);
    set_by_hand(counted, hand, (kind, &court), &calendar)
        .map_err(|error: DeadlineError| invalid("fatal_deadline", &error.to_string()))
}

fn hand_date_allowed(deadline: &Deadline, hand: HandDate) -> laravel::Result<()> {
    let today = laravel::now().in_tz(FIRM_TIMEZONE)?.date();
    if hand.fatal < today {
        return Err(invalid("fatal_deadline", "A nova data não pode estar no passado."));
    }
    if hand.fatal == deadline.fatal_deadline {
        return Err(invalid("fatal_deadline", "Esta já é a data do prazo."));
    }
    if hand.fatal > today + 5.years() {
        return Err(invalid(
            "fatal_deadline",
            "Confira o ano: a data está a mais de 5 anos.",
        ));
    }
    if kind_of(deadline).is_some_and(|kind| !hand.basis.applies_to(kind)) {
        return Err(invalid(
            "basis",
            "Este fundamento é do processo civil e não vale para este tipo de prazo. Escolha outro fundamento e \
             explique no motivo.",
        ));
    }
    Ok(())
}

/// Closes a deadline that should not exist. The row, its dates and its proofs stay.
pub async fn cancel(legal_case: &LegalCase, actor: &User, seen: Seen, reason: &str) -> laravel::Result<Deadline> {
    let deadline = db::transaction(async |_| {
        let before = changeable(legal_case, seen).await?;
        let mut deadline = before.clone();
        update!(deadline {
            cancelled_at: Some(laravel::now().timestamp()),
            cancelled_by_id: Some(actor.id),
        })
        .await?;
        PublicationReview::close_for_cancelled(&deadline, actor).await?;
        reopen_for_cancelled(&deadline, actor).await?;
        settle(DeadlineChangeKind::Cancelled, &before, &deadline, actor, reason).await?;
        Ok(deadline)
    })
    .await?;
    notify_deadline_cancelled(&deadline, legal_case, actor.id).await?;
    Ok(deadline)
}

/// The locked deadline, if it may still change and is still the one the person saw.
async fn changeable(legal_case: &LegalCase, seen: Seen) -> laravel::Result<Deadline> {
    let deadline = Deadline::locked(legal_case.firm_id, seen.deadline_id).await?;
    if let Some(message) = deadline.change_refusal() {
        return Err(invalid("workflow", message));
    }
    if deadline.revision() != seen.revision {
        return Err(invalid(
            "workflow",
            "Este prazo mudou enquanto você preenchia. Recarregue a página e confira os dados antes de alterar.",
        ));
    }
    Ok(deadline)
}

/// What every change leaves behind: its history, no proposal for the old dates, and a log row with ids and dates only
/// (the reason may describe a sealed case).
async fn settle(
    kind: DeadlineChangeKind,
    before: &Deadline,
    after: &Deadline,
    actor: &User,
    reason: &str,
) -> laravel::Result<()> {
    let change = DeadlineChange::record(kind, before, after, Some(actor.id), Some(reason)).await?;
    supersede_pending(after.id).await?;
    let action = match kind {
        DeadlineChangeKind::DateSet => "deadline.date_set",
        DeadlineChangeKind::Cancelled => "deadline.cancelled",
        _ => "deadline.corrected",
    };
    record_activity(
        Some(after.firm_id),
        Some(actor.id),
        action,
        Some("deadline"),
        Some(after.id),
        json!({
            "legal_case_id": after.legal_case_id,
            "change_id": change.id,
            "previous_fatal_deadline": before.fatal_deadline,
            "fatal_deadline": after.fatal_deadline,
            "previous_soft_deadline": before.soft_deadline,
            "soft_deadline": after.soft_deadline,
            "basis": after.hand_basis,
        }),
    )
    .await?;
    Ok(())
}
