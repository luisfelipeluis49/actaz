use laravel::auth::policy;
use laravel::db::{self, Condition};
use laravel::event::Event;
use laravel::model::{create, model, update};
use laravel::time::{Timestamp, civil::Date};
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::models::calendar_entry::{CalendarEntry, CalendarEntryStatus, CalendarScope};
use crate::models::court::Court;
use crate::models::deadline::{Deadline, request_for};
use crate::models::deadline_change::{DeadlineChange, DeadlineChangeKind};
use crate::models::deadline_kind_check::warn_counted_again;
use crate::models::publication_review::visible_deadline_ids;
use crate::models::{FirmUser, User, record_activity};
use crate::support::deadlines::{Calculation, CourtRef, format_date_br};

pub const REVIEW_PENDING: &str = "pending";
pub const REVIEW_ACCEPTED: &str = "accepted";
pub const REVIEW_DISMISSED: &str = "dismissed";
/// A newer calendar change replaced this proposal before anyone acted on it.
pub const REVIEW_SUPERSEDED: &str = "superseded";

/// Why nothing is decided about a filed deadline yet.
pub const REVIEW_WAITS: &str = "O prazo foi protocolado e aguarda a conferência. Esta revisão espera por ela: se o \
                                protocolo for devolvido, a revisão ainda pode ser aplicada.";

/// A proposed new fatal date after a calendar change. A fatal date never changes silently: a user with
/// `law.cases.manage` accepts or dismisses it (spike 0008 §7.6; ADR 0012).
#[model]
pub struct DeadlineReview {
    pub id: i64,
    pub firm_id: i64,
    pub deadline_id: i64,
    pub calendar_entry_id: Option<i64>,
    #[default]
    pub status: String,
    pub previous_fatal_deadline: Date,
    pub proposed_fatal_deadline: Date,
    pub previous_soft_deadline: Date,
    pub proposed_soft_deadline: Date,
    pub proposed_publication_date: Option<Date>,
    pub reason: String,
    pub proposed_calculation: serde_json::Value,
    pub resolved_by_id: Option<i64>,
    pub resolved_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A calendar change led to a proposal for this deadline. The deadline's lawyer is notified in the same transaction.
#[derive(Clone, Debug, Event)]
pub struct CalendarProposalMade {
    pub deadline: Deadline,
    pub review: DeadlineReview,
}

impl CalendarProposalMade {
    fn of(deadline: &Deadline, review: DeadlineReview) -> Self {
        let deadline = deadline.clone();
        Self { deadline, review }
    }
}

pub struct DeadlineReviewPolicy;

#[policy]
impl DeadlineReviewPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "law.cases.view")
            .await
            .unwrap_or(false)
    }

    pub async fn resolve(user: &User, review: &DeadlineReview) -> bool {
        review.status == REVIEW_PENDING
            && FirmUser::user_has_permission(user.id, review.firm_id, "law.cases.manage")
                .await
                .unwrap_or(false)
    }
}

impl DeadlineReview {
    /// The firm's review if its deadline's case is visible to the user (sealed cases, #28), otherwise 404.
    pub async fn find_visible(user_id: i64, firm_id: i64, id: i64) -> laravel::Result<DeadlineReview> {
        DeadlineReview::query()
            .filter(DeadlineReview::id.eq(id) & Self::visible_to(user_id, firm_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }

    /// Pending reviews of deadlines on cases the user may see, earliest proposed date first. A deadline met or
    /// cancelled in the meantime keeps its review here until someone dismisses it.
    pub async fn pending_visible(user_id: i64, firm_id: i64) -> laravel::Result<Vec<DeadlineReview>> {
        DeadlineReview::query()
            .filter(DeadlineReview::status.eq(REVIEW_PENDING) & Self::visible_to(user_id, firm_id))
            .order_by(DeadlineReview::proposed_fatal_deadline.asc())
            .order_by(DeadlineReview::id.asc())
            .get()
            .await
    }

    fn visible_to(user_id: i64, firm_id: i64) -> Condition {
        DeadlineReview::firm_id.eq(firm_id) & DeadlineReview::deadline_id.is_in(visible_deadline_ids(user_id, firm_id))
    }

    /// Applies the proposal to the deadline, with the new trail, and logs it. Refused when the deadline changed since
    /// the proposal was made, or when its facts give another date now (#519).
    pub async fn accept(self, actor: &User) -> laravel::Result<DeadlineReview> {
        db::transaction(async |_| self.apply(actor).await).await
    }

    async fn apply(self, actor: &User) -> laravel::Result<DeadlineReview> {
        let (mut review, mut deadline) = self.locked().await?;
        ensure_deadline_open(&deadline)?;
        let calculation = Box::pin(review.counted_again(&deadline)).await?;

        let before = deadline.clone();
        update!(deadline {
            fatal_deadline: calculation.fatal_date,
            soft_deadline: calculation.soft_date,
            publication_date: calculation.publication_date.or(deadline.publication_date),
            calculation: Some(serde_json::to_value(&calculation)?),
        })
        .await?;
        let kind = DeadlineChangeKind::CalendarAccepted;
        DeadlineChange::record(kind, &before, &deadline, Some(actor.id), Some(&review.reason)).await?;
        review.resolve(REVIEW_ACCEPTED, actor).await?;

        record_activity(
            Some(review.firm_id),
            Some(actor.id),
            "deadline.recalculation_accepted",
            Some("deadline"),
            Some(deadline.id),
            json!({
                "review_id": review.id,
                "previous_fatal_deadline": before.fatal_deadline,
                "fatal_deadline": deadline.fatal_deadline,
                "soft_deadline": deadline.soft_deadline,
            }),
        )
        .await?;

        Ok(review)
    }

    /// The count of the deadline as it is now, if it still gives the proposed dates. A portal date, for one, can reach a
    /// filed deadline without a change of its date, and the proposal knows nothing of it.
    async fn counted_again(&self, deadline: &Deadline) -> laravel::Result<Calculation> {
        if deadline.fatal_deadline != self.previous_fatal_deadline {
            return Err(refused(
                "A data deste prazo mudou depois desta proposta; descarte a revisão.",
            ));
        }
        engine_calculation(deadline)
            .await?
            .filter(|now| {
                (now.fatal_date, now.soft_date) == (self.proposed_fatal_deadline, self.proposed_soft_deadline)
            })
            .ok_or_else(|| {
                refused(
                    "A contagem deste prazo mudou depois desta proposta. Descarte a revisão e confira a data em \
                     “Corrigir prazo”.",
                )
            })
    }

    /// Keeps the stored dates and logs the decision.
    pub async fn dismiss(self, actor: &User) -> laravel::Result<DeadlineReview> {
        db::transaction(async |_| {
            let (mut review, deadline) = self.locked().await?;
            ensure_not_awaiting_check(&deadline)?;
            review.resolve(REVIEW_DISMISSED, actor).await?;

            record_activity(
                Some(review.firm_id),
                Some(actor.id),
                "deadline.recalculation_dismissed",
                Some("deadline"),
                Some(review.deadline_id),
                json!({
                    "review_id": review.id,
                    "fatal_deadline": review.previous_fatal_deadline,
                    "proposed_fatal_deadline": review.proposed_fatal_deadline,
                }),
            )
            .await?;

            Ok(review)
        })
        .await
    }

    /// The proposal and its deadline as they are now, locked: the deadline first, like every change of one (#519).
    async fn locked(&self) -> laravel::Result<(DeadlineReview, Deadline)> {
        let deadline = Deadline::locked(self.firm_id, self.deadline_id).await?;
        let review = DeadlineReview::query()
            .filter(
                DeadlineReview::id.eq(self.id)
                    & DeadlineReview::firm_id.eq(self.firm_id)
                    & DeadlineReview::status.eq(REVIEW_PENDING),
            )
            .lock_for_update()
            .first()
            .await?
            .ok_or_else(|| refused("Esta revisão já foi decidida. Recarregue a página."))?;
        Ok((review, deadline))
    }

    async fn resolve(&mut self, status: &str, actor: &User) -> laravel::Result<()> {
        update!(self {
            status: status.to_string(),
            resolved_by_id: Some(actor.id),
            resolved_at: Some(laravel::now().timestamp()),
        })
        .await?;
        Ok(())
    }
}

/// Open deadlines of the entry's firm scope whose stored window intersects the old or new revision's dates.
async fn affected_deadlines(
    previous: Option<&CalendarEntry>,
    current: &CalendarEntry,
) -> laravel::Result<Vec<Deadline>> {
    let range_start = previous.map_or(current.starts_on, |p| p.starts_on.min(current.starts_on));
    let range_end = previous.map_or(current.ends_on, |p| p.ends_on.max(current.ends_on));

    let mut query = Deadline::query()
        .filter(
            Deadline::completed_at.is_null() & Deadline::cancelled_at.is_null() & Deadline::trigger_date.is_not_null(),
        )
        // The window is [trigger, fatal] for forward deadlines, [fatal, trigger] for one counted back from a hearing
        // (#103, F4), and starts at the portal date when an alternate trigger is earlier (#103, F3).
        .filter(
            (Deadline::trigger_date.le(range_end) & Deadline::fatal_deadline.ge(range_start))
                | (Deadline::fatal_deadline.le(range_end) & Deadline::trigger_date.ge(range_start))
                | (Deadline::alternate_trigger_date.le(range_end) & Deadline::fatal_deadline.ge(range_start)),
        );
    if let Some(firm_id) = current.firm_id {
        query = query.filter(Deadline::firm_id.eq(firm_id));
    }
    let deadlines = query.order_by(Deadline::id.asc()).get().await?;
    Ok(deadlines)
}

/// Recomputes the open deadlines a calendar change can affect and proposes, never applies, any new fatal date.
///
/// Affected deadlines: open, with stored engine inputs, of the entry's firm (or every firm for global entries), whose
/// court the entry's scope can match, and whose window (trigger to fatal date, either way round) intersects the old or new
/// revision's dates. Returns the number of reviews created.
pub async fn recalculate_for_entry_change(
    previous: Option<&CalendarEntry>,
    current: &CalendarEntry,
    actor_id: Option<i64>,
) -> laravel::Result<usize> {
    if current.status == CalendarEntryStatus::Suggested || current.status == CalendarEntryStatus::Rejected {
        return Ok(0);
    }

    let deadlines = affected_deadlines(previous, current).await?;

    let court = match current.court_id {
        Some(id) => Court::query().filter(Court::id.eq(id)).first().await?,
        None => None,
    };

    let mut created = 0;
    for deadline in deadlines {
        let court_ref = deadline
            .court_ref
            .as_deref()
            .and_then(CourtRef::parse)
            .unwrap_or_default();
        if !scope_can_match(current, previous, court.as_ref(), &court_ref) {
            continue;
        }
        if propose(&deadline, current, actor_id).await? {
            created += 1;
        }
    }

    Ok(created)
}

fn scope_can_match(
    current: &CalendarEntry,
    previous: Option<&CalendarEntry>,
    court: Option<&Court>,
    court_ref: &CourtRef,
) -> bool {
    [Some(current), previous]
        .into_iter()
        .flatten()
        .any(|entry| match entry.scope {
            CalendarScope::National => true,
            CalendarScope::Segment => entry.segment.is_some() && entry.segment == court_ref.segment.map(i32::from),
            CalendarScope::Tribunal | CalendarScope::Unit => court.is_some_and(|c| {
                court_ref.segment.map(i32::from) == Some(c.segment)
                    && court_ref.tribunal.map(i32::from) == Some(c.tribunal_code)
            }),
        })
}

async fn propose(deadline: &Deadline, entry: &CalendarEntry, actor_id: Option<i64>) -> laravel::Result<bool> {
    let Some(calculation) = engine_calculation(deadline).await? else {
        return Ok(false);
    };

    supersede_pending(deadline.id).await?;
    if calculation.fatal_date == deadline.fatal_deadline {
        return Ok(false);
    }

    record_proposal(deadline, entry, &calculation, actor_id).await?;
    Ok(true)
}

/// The engine's calculation for the deadline's stored inputs; `None` when they are missing, the engine refuses, or the
/// date came from a decision and not from a count (#519).
async fn engine_calculation(deadline: &Deadline) -> laravel::Result<Option<Calculation>> {
    if deadline.hand_basis.is_some() {
        return Ok(None);
    }
    let Some(request) = request_for(deadline) else {
        return Ok(None);
    };
    let calendar = crate::models::deadline::calendar_for(deadline.firm_id, &request).await?;
    let Ok(mut calculation) = calendar.calculate(&request) else {
        return Ok(None);
    };
    warn_counted_again(&mut calculation, &request, deadline).await?;
    Ok(Some(calculation))
}

/// Stores the pending proposal, logs its creation and announces it.
async fn record_proposal(
    deadline: &Deadline,
    entry: &CalendarEntry,
    calculation: &Calculation,
    actor_id: Option<i64>,
) -> laravel::Result<()> {
    let review = create!(DeadlineReview {
        firm_id: deadline.firm_id,
        deadline_id: deadline.id,
        calendar_entry_id: Some(entry.id),
        status: REVIEW_PENDING.to_string(),
        previous_fatal_deadline: deadline.fatal_deadline,
        proposed_fatal_deadline: calculation.fatal_date,
        previous_soft_deadline: deadline.soft_deadline,
        proposed_soft_deadline: calculation.soft_date,
        proposed_publication_date: calculation.publication_date,
        reason: reason_for(entry),
        proposed_calculation: serde_json::to_value(calculation)?,
    })
    .await?;

    record_activity(
        Some(deadline.firm_id),
        actor_id,
        "deadline.review_created",
        Some("deadline"),
        Some(deadline.id),
        json!({
            "review_id": review.id,
            "calendar_entry_id": entry.id,
            "entry_key": entry.entry_key,
            "revision": entry.revision,
            "previous_fatal_deadline": deadline.fatal_deadline,
            "proposed_fatal_deadline": calculation.fatal_date,
        }),
    )
    .await?;
    CalendarProposalMade::of(deadline, review).dispatch().await
}

/// A review can only be accepted while the deadline is still open.
fn ensure_deadline_open(deadline: &Deadline) -> laravel::Result<()> {
    ensure_not_awaiting_check(deadline)?;
    let message = if deadline.completed_at.is_some() {
        "O prazo já foi cumprido; descarte a revisão."
    } else if deadline.cancelled_at.is_some() {
        "O prazo foi cancelado; descarte a revisão."
    } else {
        return Ok(());
    };
    Err(refused(message))
}

/// While a filing waits for the double check, the review waits too: if the filing is returned, the new date matters
/// again (#519).
fn ensure_not_awaiting_check(deadline: &Deadline) -> laravel::Result<()> {
    if deadline.awaits_double_check() {
        return Err(refused(REVIEW_WAITS));
    }
    Ok(())
}

fn refused(message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add("review", message.to_string());
    errors.into()
}

/// Marks the deadline's pending proposals as superseded (also used when a #91 decision changes the deadline).
pub(crate) async fn supersede_pending(deadline_id: i64) -> laravel::Result<()> {
    let pending = DeadlineReview::query()
        .filter(DeadlineReview::deadline_id.eq(deadline_id) & DeadlineReview::status.eq(REVIEW_PENDING))
        .get()
        .await?;
    for mut review in pending {
        update!(review {
            status: REVIEW_SUPERSEDED.to_string()
        })
        .await?;
    }
    Ok(())
}

fn reason_for(entry: &CalendarEntry) -> String {
    let change = match (entry.status, entry.revision) {
        (CalendarEntryStatus::Revoked, _) => "entrada revogada",
        (_, 1) => "nova entrada",
        _ => "entrada revisada",
    };
    let period = if entry.starts_on == entry.ends_on {
        format_date_br(entry.starts_on)
    } else {
        format!(
            "{} a {}",
            format_date_br(entry.starts_on),
            format_date_br(entry.ends_on)
        )
    };
    let mut reason = format!(
        "Calendário forense: {change} — {} ({period}; {})",
        entry.title, entry.legal_basis
    );
    if let Some(note) = &entry.change_reason {
        reason.push_str(&format!(". Motivo: {note}"));
    }
    reason.chars().take(1000).collect()
}
