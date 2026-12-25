//! Reviews of deadlines whose source publication was cancelled or changed (#91). Behaviour spec:
//! `docs/domain/publication-reviews.md`.

pub mod decisions;
pub mod previews;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::court::{UnitChoices, unit_choices};
use crate::models::deadline_kind_check::warn_counted_again;
use crate::models::sealed_case_view::SURFACE_PUBLICATION_REVIEW;
use crate::models::{
    Deadline, LegalCase, Publication, PublicationReview, PublicationReviewPolicy, SealedCaseView, Task, User,
};
use crate::support::deadlines::{CourtRef, TriggerKind};
use crate::support::legal_notes::shown_calculation;

/// A pending review as listed on the Prazos page and counted on the dashboard.
#[derive(Serialize)]
pub struct PublicationReviewRow {
    pub id: i64,
    pub kind: String,
    pub deadline_id: i64,
    pub deadline_title: String,
    pub case_label: String,
    pub fatal_deadline: civil::Date,
    pub assignee_id: Option<i64>,
    pub publication_id: i64,
    pub tribunal: String,
    pub flagged_at: Timestamp,
}

#[derive(Serialize)]
struct ReviewView {
    id: i64,
    kind: String,
    status: String,
    fatal_deadline_before: civil::Date,
    fatal_deadline_after: Option<civil::Date>,
    trigger_date_after: Option<civil::Date>,
    decision_reason: Option<String>,
    decided_by_name: Option<String>,
    decided_at: Option<Timestamp>,
    flagged_at: Timestamp,
}

#[derive(Serialize)]
struct DeadlineView {
    id: i64,
    title: String,
    kind: String,
    trigger_kind: Option<TriggerKind>,
    trigger_date: Option<civil::Date>,
    length: Option<i32>,
    unit: Option<String>,
    soft_deadline: civil::Date,
    fatal_deadline: civil::Date,
    assignee_name: Option<String>,
    is_open: bool,
    completed: bool,
    cancelled: bool,
    can_recalculate: bool,
    /// Its date was set by hand; a recalculation replaces it (#519).
    set_by_hand: bool,
    /// Filed: the review waits for the double check.
    awaits_check: bool,
    court_ref: Option<String>,
    calculation: Option<serde_json::Value>,
    /// What the decision sends back: it is about this deadline, not about a later one (#519).
    revision: String,
}

#[derive(Serialize)]
struct PublicationView {
    id: i64,
    tribunal: String,
    availability_date: civil::Date,
    publication_date: Option<civil::Date>,
    cancelled: bool,
    cancelled_on: Option<civil::Date>,
    cancellation_reason: Option<String>,
}

#[derive(Serialize)]
struct CaseView {
    id: i64,
    title: String,
    case_number: Option<String>,
}

/// Open tasks of the deadline's case. Tasks have no link to publications or deadlines (#26/#27), so these are listed
/// for the lawyer to check by hand; none is changed automatically.
#[derive(Serialize)]
struct TaskView {
    id: i64,
    title: String,
    status: String,
    due_on: Option<civil::Date>,
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let review = PublicationReview::find_visible(user.id, ctx.firm.id, id).await?;
    user.authorize(PublicationReviewPolicy::view, &review).await?;

    let deadline = review.deadline().await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, deadline.legal_case_id).await?;
    SealedCaseView::record(user.id, &legal_case, SURFACE_PUBLICATION_REVIEW).await?;
    let publication = Publication::query()
        .filter(Publication::id.eq(review.publication_id) & Publication::firm_id.eq(ctx.firm.id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let tasks = open_tasks(ctx.firm.id, legal_case.id).await?;

    let correction = correction_view(&review, &deadline, &publication).await?;
    let suggested_trigger_date = correction
        .as_ref()
        .map(|c| c.trigger_date)
        .or_else(|| suggested_trigger_date(&deadline, &publication));
    let can_decide = PublicationReviewPolicy::decide(&user, &review).await;
    let court_units = court_units(&deadline).await?;

    Ok(inertia::render(
        "Erp/Law/PublicationReviews/Show",
        props! {
            firm => ctx.firm,
            review => review_view(&review).await?,
            deadline => deadline_view(deadline).await?,
            publication => publication_view(&user, publication).await?,
            legal_case => case_view(&legal_case),
            tasks => tasks,
            suggested_trigger_date => suggested_trigger_date,
            correction => correction,
            can_decide => can_decide,
            court_units => court_units,
        },
    )
    .without_ssr())
}

/// The units of the deadline's own court, for a recalculation (#430). Nothing is filled in from the publication here:
/// the deadline keeps what was saved unless the lawyer chooses another unit.
async fn court_units(deadline: &Deadline) -> laravel::Result<UnitChoices> {
    let court = deadline.court_ref.as_deref().and_then(CourtRef::parse);
    unit_choices(&court.unwrap_or_default()).await
}

async fn open_tasks(firm_id: i64, case_id: i64) -> laravel::Result<Vec<TaskView>> {
    let tasks = Task::query()
        .filter(Task::firm_id.eq(firm_id) & Task::legal_case_id.eq(case_id) & Task::completed_at.is_null())
        .filter(Task::status.ne("done"))
        .order_by(Task::due_on.asc())
        .order_by(Task::id.asc())
        .get()
        .await?;
    Ok(tasks
        .into_iter()
        .map(|t| TaskView {
            id: t.id,
            title: t.title,
            status: t.status,
            due_on: t.due_on,
        })
        .collect())
}

fn case_view(legal_case: &LegalCase) -> CaseView {
    let text = legal_case.text();
    CaseView {
        id: legal_case.id,
        title: text.title,
        case_number: text.case_number,
    }
}

/// The source's reason is text about the case the publication is on now: it is left out for someone who may not see
/// that case (#519).
async fn publication_view(user: &User, publication: Publication) -> laravel::Result<PublicationView> {
    let sees_case = LegalCase::can_view_id(user.id, publication.firm_id, publication.legal_case_id).await?;
    Ok(PublicationView {
        cancelled: publication.is_cancelled(),
        id: publication.id,
        tribunal: publication.tribunal,
        availability_date: publication.availability_date,
        publication_date: publication.publication_date,
        cancelled_on: publication.cancelled_on,
        cancellation_reason: publication.cancellation_reason.filter(|_| sees_case),
    })
}

/// Pending reviews the user may see (sealed cases, #28), with case labels read through `LegalCase::text()`.
pub async fn pending_rows(user: &User, firm_id: i64) -> laravel::Result<Vec<PublicationReviewRow>> {
    let mut rows = Vec::new();
    for review in PublicationReview::pending_visible(user.id, firm_id).await? {
        let deadline = review.deadline().await?;
        let Some(legal_case) = LegalCase::query()
            .filter(LegalCase::id.eq(deadline.legal_case_id) & LegalCase::visible_to(user.id, firm_id))
            .first()
            .await?
        else {
            continue;
        };
        let tribunal = Publication::query()
            .filter(Publication::id.eq(review.publication_id) & Publication::firm_id.eq(firm_id))
            .first()
            .await?
            .map(|p| p.tribunal)
            .unwrap_or_default();
        let text = legal_case.text();

        rows.push(PublicationReviewRow {
            id: review.id,
            kind: review.kind,
            deadline_id: deadline.id,
            deadline_title: deadline.title,
            case_label: text.case_number.unwrap_or(text.title),
            fatal_deadline: deadline.fatal_deadline,
            assignee_id: deadline.assignee_id,
            publication_id: review.publication_id,
            tribunal,
            flagged_at: review.updated_at,
        });
    }
    Ok(rows)
}

/// #107, #81 round 2 G5: for a corrected communication the original (earlier) fatal date stays active, and the date
/// counted from the correction is shown for the lawyer to choose. Computed by the #24 engine with the deadline's
/// stored rule; nothing is saved until the lawyer decides.
#[derive(Serialize)]
struct CorrectionView {
    /// The correction's date: the publication's new availability date when DJEN changed it, otherwise the São Paulo
    /// date ActaZ first saw the corrected content (DJEN sends no correction date).
    trigger_date: civil::Date,
    /// Whether `trigger_date` is the new availability date (`true`) or the detection date (`false`).
    from_new_availability: bool,
    fatal_deadline: Option<civil::Date>,
    calculation: Option<serde_json::Value>,
    error: Option<String>,
}

fn needs_correction(review: &PublicationReview, deadline: &Deadline, publication: &Publication) -> bool {
    let open = deadline.completed_at.is_none() && deadline.cancelled_at.is_none();
    review.kind == crate::models::publication_review::KIND_CHANGED
        && review.status == crate::models::publication_review::STATUS_PENDING
        && !publication.is_cancelled()
        && open
        // Only a deadline counted from the DJEN availability date moves with the communication; other triggers
        // (publication, intimation, manual) keep the old suggestion.
        && deadline.trigger_kind == Some(TriggerKind::Availability)
}

async fn correction_view(
    review: &PublicationReview,
    deadline: &Deadline,
    publication: &Publication,
) -> laravel::Result<Option<CorrectionView>> {
    if !needs_correction(review, deadline, publication) {
        return Ok(None);
    }
    let Some(mut request) = crate::models::deadline::request_for(deadline) else {
        return Ok(None);
    };
    let original = deadline.availability_date.or(deadline.trigger_date);
    let from_new_availability = original.is_some_and(|d| publication.availability_date > d);
    let trigger_date = if from_new_availability {
        publication.availability_date
    } else {
        crate::services::stagnation::sao_paulo_date(review.created_at)?
    };
    request.trigger_date = trigger_date;

    let calendar = crate::models::deadline::court_calendar(deadline.firm_id, &request.court, trigger_date).await?;
    let (fatal_deadline, calculation, error) = match calendar.calculate(&request) {
        Ok(mut c) => {
            warn_counted_again(&mut c, &request, deadline).await?;
            let shown = serde_json::to_value(&c).ok().map(shown_calculation);
            (Some(c.fatal_date), shown, None)
        }
        Err(e) => (None, None, Some(e.to_string())),
    };
    Ok(Some(CorrectionView {
        trigger_date,
        from_new_availability,
        fatal_deadline,
        calculation,
        error,
    }))
}

pub fn show_path(id: i64) -> String {
    format!("/erp/juridico/prazos/revisoes-publicacao/{id}")
}

/// The trigger date offered for a recalculation: the publication's (new) availability date when the deadline counts
/// from availability, otherwise the deadline's own trigger date. The lawyer always confirms or changes it.
fn suggested_trigger_date(deadline: &Deadline, publication: &Publication) -> Option<civil::Date> {
    match deadline.trigger_kind {
        Some(TriggerKind::Availability) if !publication.is_cancelled() => Some(publication.availability_date),
        _ => deadline.trigger_date,
    }
}

async fn review_view(review: &PublicationReview) -> laravel::Result<ReviewView> {
    let decided_by_name = match review.decided_by_id {
        Some(id) => User::find(id).await?.map(|u| u.name),
        None => None,
    };
    Ok(ReviewView {
        id: review.id,
        kind: review.kind.clone(),
        status: review.status.clone(),
        fatal_deadline_before: review.fatal_deadline_before,
        fatal_deadline_after: review.fatal_deadline_after,
        trigger_date_after: review.trigger_date_after,
        decision_reason: review.decision_reason.clone(),
        decided_by_name,
        decided_at: review.decided_at,
        flagged_at: review.created_at,
    })
}

async fn deadline_view(deadline: Deadline) -> laravel::Result<DeadlineView> {
    let assignee_name = match deadline.assignee_id {
        Some(id) => User::find(id).await?.map(|u| u.name),
        None => None,
    };
    let completed = deadline.completed_at.is_some();
    let cancelled = deadline.cancelled_at.is_some();
    let can_recalculate = crate::models::deadline::request_for(&deadline).is_some();

    Ok(DeadlineView {
        revision: deadline.revision(),
        is_open: !completed && !cancelled,
        set_by_hand: deadline.hand_basis.is_some(),
        awaits_check: deadline.awaits_double_check(),
        unit: deadline
            .unit
            .and_then(|u| serde_json::to_value(u).ok())
            .and_then(|v| v.as_str().map(ToString::to_string)),
        id: deadline.id,
        title: deadline.title,
        kind: deadline.kind,
        trigger_kind: deadline.trigger_kind,
        trigger_date: deadline.trigger_date,
        length: deadline.length,
        soft_deadline: deadline.soft_deadline,
        fatal_deadline: deadline.fatal_deadline,
        assignee_name,
        completed,
        cancelled,
        can_recalculate,
        court_ref: deadline.court_ref,
        calculation: deadline.calculation.map(shown_calculation),
    })
}
