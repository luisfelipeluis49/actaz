//! What still waits for a decision about the date of a deadline (#519, ADR 0097). A filed deadline keeps its date until
//! it is returned, so whoever checks the filing must know that the date itself is in question: once they approve it,
//! nobody can decide any more. It informs and never blocks the double check.

use laravel::time::civil::Date;
use serde::Serialize;

use crate::models::deadline::{calendar_for, request_for};
use crate::models::deadline_review::REVIEW_PENDING;
use crate::models::publication_review::STATUS_PENDING;
use crate::models::{Deadline, DeadlineChange, DeadlineChangeKind, DeadlineReview, PublicationReview};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingKind {
    PublicationCancelled,
    PublicationChanged,
    CalendarProposal,
    /// The portal intimation of the same act gives an earlier date than the one in force.
    PortalDate,
}

#[derive(Clone, Debug, Serialize)]
pub struct PendingDecision {
    pub kind: PendingKind,
    /// The fatal date the deadline would have, when it is known already.
    pub fatal_deadline: Option<Date>,
    /// Where the decision is taken; `None` when it is on the page of the deadline.
    pub href: Option<String>,
}

/// The open questions about the date of this deadline; none once it is met or cancelled.
pub async fn pending_decisions(deadline: &Deadline) -> laravel::Result<Vec<PendingDecision>> {
    if deadline.completed_at.is_some() || deadline.cancelled_at.is_some() {
        return Ok(Vec::new());
    }
    let mut pending = publication_reviews(deadline).await?;
    pending.extend(calendar_proposals(deadline).await?);
    pending.extend(earlier_portal_date(deadline).await?.map(|date| PendingDecision {
        kind: PendingKind::PortalDate,
        fatal_deadline: Some(date),
        href: None,
    }));
    Ok(pending)
}

async fn publication_reviews(deadline: &Deadline) -> laravel::Result<Vec<PendingDecision>> {
    let reviews = PublicationReview::query()
        .filter(
            PublicationReview::firm_id.eq(deadline.firm_id)
                & PublicationReview::deadline_id.eq(deadline.id)
                & PublicationReview::status.eq(STATUS_PENDING),
        )
        .order_by(PublicationReview::id.asc())
        .get()
        .await?;
    let pending = reviews.into_iter().map(|review| PendingDecision {
        kind: match review.kind.as_str() {
            "cancelled" => PendingKind::PublicationCancelled,
            _ => PendingKind::PublicationChanged,
        },
        fatal_deadline: None,
        href: Some(format!("/erp/juridico/prazos/revisoes-publicacao/{}", review.id)),
    });
    Ok(pending.collect())
}

async fn calendar_proposals(deadline: &Deadline) -> laravel::Result<Vec<PendingDecision>> {
    let proposals = DeadlineReview::query()
        .filter(
            DeadlineReview::firm_id.eq(deadline.firm_id)
                & DeadlineReview::deadline_id.eq(deadline.id)
                & DeadlineReview::status.eq(REVIEW_PENDING),
        )
        .order_by(DeadlineReview::id.asc())
        .get()
        .await?;
    let pending = proposals.into_iter().map(|proposal| PendingDecision {
        kind: PendingKind::CalendarProposal,
        fatal_deadline: Some(proposal.proposed_fatal_deadline),
        href: Some("/erp/juridico/prazos".to_string()),
    });
    Ok(pending.collect())
}

/// The fatal date counted with the portal date, when that is earlier than the date in force and nobody changed the
/// deadline since the portal date arrived. A date set by hand is compared too.
async fn earlier_portal_date(deadline: &Deadline) -> laravel::Result<Option<Date>> {
    if deadline.alternate_trigger_kind.is_none() {
        return Ok(None);
    }
    let last = DeadlineChange::all_for(deadline).await?.into_iter().next();
    if last.is_none_or(|change| change.kind != DeadlineChangeKind::PortalAdded) {
        return Ok(None);
    }
    let Some(request) = request_for(deadline) else {
        return Ok(None);
    };
    let calendar = calendar_for(deadline.firm_id, &request).await?;
    let counted = calendar.calculate(&request).ok().map(|count| count.fatal_date);
    Ok(counted.filter(|date| *date < deadline.fatal_deadline))
}
