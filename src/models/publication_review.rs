//! Reviews of deadlines whose source publication was cancelled or changed (#91, ADR 0016,
//! `docs/domain/publication-reviews.md`).
//!
//! The import (#27) only *flags* derived deadlines. A lawyer with `law.cases.manage` decides: keep, recalculate
//! through the #24 engine with a trigger date they confirm, or cancel. A fatal date is never changed without that
//! decision, and every step is logged in `activity_log` with ids and dates only (sealed cases, #28).

use std::collections::HashMap;

use laravel::auth::policy;
use laravel::db::{self, Builder};
use laravel::model::{model, update};
use laravel::prelude::Enum;
use laravel::time::{Timestamp, civil::Date};
use laravel::validation::InvalidInput;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::models::court::choose_unit;
use crate::models::deadline::{calculate_or_invalid, request_for};
use crate::models::deadline_change::{DeadlineChange, DeadlineChangeKind};
use crate::models::deadline_kind_check::warn_counted_again;
use crate::models::deadline_review::{REVIEW_WAITS, supersede_pending};
use crate::models::{Deadline, FirmUser, LegalCase, User, record_activity};
use crate::support::deadlines::{Calculation, CourtRef, DeadlineRequest, HandBasis, TriggerKind};

/// The source cancelled the publication (`ativo = false`, `data_cancelamento` or `motivo_cancelamento`).
pub const KIND_CANCELLED: &str = "cancelled";
/// The source changed the publication's content (a new `content_sha256`).
pub const KIND_CHANGED: &str = "changed";

pub const STATUS_PENDING: &str = "pending";
pub const STATUS_KEPT: &str = "kept";
pub const STATUS_RECALCULATED: &str = "recalculated";
pub const STATUS_CANCELLED: &str = "cancelled";

pub const DEADLINE_SUBJECT: &str = "deadline";

/// A flagged deadline awaiting (or after) a lawyer's decision. At most one pending review per deadline (partial
/// unique index); a further change while pending updates it.
#[model]
pub struct PublicationReview {
    pub id: i64,
    pub firm_id: i64,
    pub publication_id: i64,
    pub deadline_id: i64,
    /// [`KIND_CANCELLED`] or [`KIND_CHANGED`].
    pub kind: String,
    #[default]
    pub status: String,
    /// Content hash the deadline was created from (or last reviewed against).
    pub previous_sha256: String,
    /// Content hash the source now returns.
    pub current_sha256: String,
    pub fatal_deadline_before: Date,
    pub fatal_deadline_after: Option<Date>,
    pub trigger_date_after: Option<Date>,
    pub decision_reason: Option<String>,
    pub decided_by_id: Option<i64>,
    pub decided_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// What the lawyer decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ReviewDecision {
    /// Nothing changes on the deadline.
    Keep,
    /// Re-run the engine with the same rule and a trigger date the lawyer confirms.
    Recalculate,
    /// Close the deadline as cancelled (`cancelled_at`, `cancelled_by_id`, `cancellation_reason`).
    Cancel,
}

/// The decision as the form sends it.
pub struct ReviewAnswer {
    pub decision: ReviewDecision,
    /// Required to recalculate, like the fatal date the user saw in the preview.
    pub trigger_date: Option<Date>,
    pub confirmed_fatal_deadline: Option<Date>,
    pub court_ref: Option<String>,
    /// Required to cancel.
    pub reason: Option<String>,
    /// [`Deadline::revision`] when the page was opened: a recalculation or a cancellation decides about that deadline,
    /// not about one that somebody changed meanwhile (#519).
    pub seen_revision: Option<String>,
}

pub struct PublicationReviewPolicy;

#[policy]
impl PublicationReviewPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "law.cases.view")
            .await
            .unwrap_or(false)
    }

    pub async fn view(user: &User, review: &PublicationReview) -> bool {
        FirmUser::user_has_permission(user.id, review.firm_id, "law.cases.view")
            .await
            .unwrap_or(false)
    }

    /// Only a pending review can be decided, once, by a user with `law.cases.manage`.
    pub async fn decide(user: &User, review: &PublicationReview) -> bool {
        review.is_pending()
            && FirmUser::user_has_permission(user.id, review.firm_id, "law.cases.manage")
                .await
                .unwrap_or(false)
    }
}

impl PublicationReview {
    pub fn is_pending(&self) -> bool {
        self.status == STATUS_PENDING
    }

    /// The firm's review if its deadline's case is visible to the user (sealed cases, #28), otherwise 404.
    pub async fn find_visible(user_id: i64, firm_id: i64, id: i64) -> laravel::Result<PublicationReview> {
        PublicationReview::query()
            .filter(
                PublicationReview::id.eq(id)
                    & PublicationReview::firm_id.eq(firm_id)
                    & PublicationReview::deadline_id.is_in(visible_deadline_ids(user_id, firm_id)),
            )
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }

    /// Pending reviews of deadlines on cases the user may see, oldest fatal date first.
    pub async fn pending_visible(user_id: i64, firm_id: i64) -> laravel::Result<Vec<PublicationReview>> {
        PublicationReview::query()
            .filter(
                PublicationReview::firm_id.eq(firm_id)
                    & PublicationReview::status.eq(STATUS_PENDING)
                    & PublicationReview::deadline_id.is_in(visible_deadline_ids(user_id, firm_id)),
            )
            .order_by(PublicationReview::fatal_deadline_before.asc())
            .order_by(PublicationReview::id.asc())
            .get()
            .await
    }

    /// Deadline id to pending review id for the firm, for warnings on lists the caller already scoped to visible
    /// cases.
    pub async fn pending_by_deadline(firm_id: i64) -> laravel::Result<HashMap<i64, i64>> {
        Ok(PublicationReview::query()
            .filter(PublicationReview::firm_id.eq(firm_id) & PublicationReview::status.eq(STATUS_PENDING))
            .get()
            .await?
            .into_iter()
            .map(|r| (r.deadline_id, r.id))
            .collect())
    }

    /// The flagged deadline, scoped to the review's firm.
    pub async fn deadline(&self) -> laravel::Result<Deadline> {
        Deadline::query()
            .filter(Deadline::id.eq(self.deadline_id) & Deadline::firm_id.eq(self.firm_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }

    /// Applies the decision and logs it.
    pub async fn decide(self, actor: &User, answer: ReviewAnswer) -> laravel::Result<PublicationReview> {
        if !self.is_pending() {
            return Err(invalid("decision", "Esta revisão já foi decidida."));
        }
        let reason = answer.reason.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
        let seen = answer.seen_revision.as_deref();

        match answer.decision {
            ReviewDecision::Keep => db::transaction(async |_| Box::pin(self.keep(actor, reason)).await).await,
            ReviewDecision::Recalculate => {
                let Some(trigger_date) = answer.trigger_date else {
                    return Err(invalid("trigger_date", "Informe a data do marco inicial."));
                };
                let Some(confirmed) = answer.confirmed_fatal_deadline else {
                    return Err(invalid(
                        "trigger_date",
                        "Confira o novo prazo fatal calculado antes de salvar.",
                    ));
                };
                let confirmed = (trigger_date, confirmed);
                let recalculated = self.recalculate(actor, seen, confirmed, answer.court_ref, reason);
                db::transaction(async |_| Box::pin(recalculated).await).await
            }
            ReviewDecision::Cancel => {
                let Some(reason) = reason else {
                    return Err(invalid("reason", "Informe o motivo do cancelamento do prazo."));
                };
                db::transaction(async |_| Box::pin(self.cancel(actor, seen, reason)).await).await
            }
        }
    }

    async fn keep(mut self, actor: &User, reason: Option<String>) -> laravel::Result<PublicationReview> {
        let deadline = self.locked_deadline().await?;
        self.resolve(STATUS_KEPT, actor, reason, None, None).await?;

        record_activity(
            Some(self.firm_id),
            Some(actor.id),
            "deadline.publication_review_kept",
            Some(DEADLINE_SUBJECT),
            Some(deadline.id),
            json!({
                "review_id": self.id,
                "publication_id": self.publication_id,
                "kind": self.kind,
                "fatal_deadline": deadline.fatal_deadline,
            }),
        )
        .await?;

        Ok(self)
    }

    async fn recalculate(
        mut self,
        actor: &User,
        seen: Option<&str>,
        (trigger_date, confirmed_fatal_deadline): (Date, Date),
        court_ref: Option<String>,
        reason: Option<String>,
    ) -> laravel::Result<PublicationReview> {
        let mut deadline = self.open_deadline(seen).await?;
        let changes = (trigger_date, court_ref.as_deref());
        let (request, calculation) =
            confirmed_recalculation(self.firm_id, &deadline, changes, confirmed_fatal_deadline).await?;

        let before = deadline.clone();
        update!(deadline {
            hand_basis: None::<HandBasis>,
            trigger_date: Some(trigger_date),
            availability_date: (request.trigger_kind == TriggerKind::Availability)
                .then_some(trigger_date)
                .or(deadline.availability_date),
            publication_date: calculation.publication_date,
            court_ref: request.court.code().or(deadline.court_ref.clone()),
            soft_deadline: calculation.soft_date,
            fatal_deadline: calculation.fatal_date,
            calculation: Some(serde_json::to_value(&calculation)?),
        })
        .await?;
        let kind = DeadlineChangeKind::PublicationRecalculated;
        DeadlineChange::record(kind, &before, &deadline, Some(actor.id), reason.as_deref()).await?;
        // A pending #25 proposal was computed from the old trigger date, so it no longer applies...
        supersede_pending(deadline.id).await?;
        let (fatal, trigger) = (Some(calculation.fatal_date), Some(trigger_date));
        self.resolve(STATUS_RECALCULATED, actor, reason, fatal, trigger).await?;
        self.log_recalculation(actor, &deadline, before.fatal_deadline, trigger_date, &calculation)
            .await?;

        Ok(self)
    }

    async fn log_recalculation(
        &self,
        actor: &User,
        deadline: &Deadline,
        previous_fatal: Date,
        trigger_date: Date,
        calculation: &Calculation,
    ) -> laravel::Result<()> {
        record_activity(
            Some(self.firm_id),
            Some(actor.id),
            "deadline.publication_review_recalculated",
            Some(DEADLINE_SUBJECT),
            Some(deadline.id),
            json!({
                "review_id": self.id,
                "publication_id": self.publication_id,
                "kind": self.kind,
                "trigger_date": trigger_date,
                "court_ref": deadline.court_ref,
                "previous_fatal_deadline": previous_fatal,
                "fatal_deadline": deadline.fatal_deadline,
                "soft_deadline": deadline.soft_deadline,
                "rule_version": calculation.rule_version,
            }),
        )
        .await?;
        Ok(())
    }

    async fn cancel(mut self, actor: &User, seen: Option<&str>, reason: String) -> laravel::Result<PublicationReview> {
        let mut deadline = self.open_deadline(seen).await?;
        let before = deadline.clone();

        update!(deadline {
            cancelled_at: Some(laravel::now().timestamp()),
            cancelled_by_id: Some(actor.id),
            cancellation_reason: Some(reason.clone()),
        })
        .await?;
        let kind = DeadlineChangeKind::PublicationCancelled;
        DeadlineChange::record(kind, &before, &deadline, Some(actor.id), Some(&reason)).await?;
        supersede_pending(deadline.id).await?;
        self.resolve(STATUS_CANCELLED, actor, Some(reason), None, None).await?;

        // The reason is free text that may describe a sealed case, so only ids and dates are logged (#28)...
        record_activity(
            Some(self.firm_id),
            Some(actor.id),
            "deadline.cancelled",
            Some(DEADLINE_SUBJECT),
            Some(deadline.id),
            json!({
                "review_id": self.id,
                "publication_id": self.publication_id,
                "kind": self.kind,
                "legal_case_id": deadline.legal_case_id,
                "fatal_deadline": deadline.fatal_deadline,
            }),
        )
        .await?;

        Ok(self)
    }

    /// The deadline, locked, while this review still waits for a decision. A filed deadline waits for its double check
    /// first: if the filing is returned, the review matters again (#519).
    async fn locked_deadline(&self) -> laravel::Result<Deadline> {
        let deadline = Deadline::locked(self.firm_id, self.deadline_id).await?;
        let still_pending = PublicationReview::query()
            .filter(PublicationReview::id.eq(self.id) & PublicationReview::status.eq(STATUS_PENDING))
            .exists()
            .await?;
        if !still_pending {
            return Err(invalid("decision", "Esta revisão já foi decidida."));
        }
        if deadline.awaits_double_check() {
            return Err(invalid("decision", REVIEW_WAITS));
        }
        Ok(deadline)
    }

    /// [`Self::locked_deadline`], if it may still change and is the one the person saw: one closed in the meantime can
    /// only stay as it is, and a date set meanwhile is not replaced by an old page.
    async fn open_deadline(&self, seen: Option<&str>) -> laravel::Result<Deadline> {
        let deadline = self.locked_deadline().await?;
        if deadline.completed_at.is_some() || deadline.cancelled_at.is_some() {
            return Err(invalid(
                "decision",
                "O prazo já foi encerrado; só é possível mantê-lo como está.",
            ));
        }
        deadline.ensure_seen(seen, "decision")?;
        Ok(deadline)
    }

    /// Closes the pending review of a deadline someone cancelled on its own page (#519): nothing is left to decide.
    /// The reason stays, encrypted, in the deadline's history.
    pub async fn close_for_cancelled(deadline: &Deadline, actor: &User) -> laravel::Result<()> {
        let pending = PublicationReview::query()
            .filter(
                PublicationReview::firm_id.eq(deadline.firm_id)
                    & PublicationReview::deadline_id.eq(deadline.id)
                    & PublicationReview::status.eq(STATUS_PENDING),
            )
            .first()
            .await?;
        if let Some(mut review) = pending {
            review.resolve(STATUS_CANCELLED, actor, None, None, None).await?;
        }
        Ok(())
    }

    async fn resolve(
        &mut self,
        status: &str,
        actor: &User,
        reason: Option<String>,
        fatal_deadline_after: Option<Date>,
        trigger_date_after: Option<Date>,
    ) -> laravel::Result<()> {
        update!(self {
            status: status.to_string(),
            decision_reason: reason,
            fatal_deadline_after: fatal_deadline_after,
            trigger_date_after: trigger_date_after,
            decided_by_id: Some(actor.id),
            decided_at: Some(laravel::now().timestamp()),
        })
        .await?;
        Ok(())
    }
}

/// Subquery of the firm's deadline ids whose case the user may see (`LegalCase::visible_ids`, #28).
pub fn visible_deadline_ids(user_id: i64, firm_id: i64) -> Builder {
    Deadline::query()
        .filter(Deadline::firm_id.eq(firm_id) & Deadline::legal_case_id.is_in(LegalCase::visible_ids(user_id, firm_id)))
        .select_column(Deadline::id)
}

/// The court a recalculation uses: the stored one, unless the lawyer chose another unit of the same court (#430).
pub async fn recalculation_court(stored: CourtRef, chosen: Option<&str>) -> laravel::Result<CourtRef> {
    let chosen = chosen.map(str::trim).filter(|code| !code.is_empty());
    let Some(code) = chosen.filter(|code| stored.code().as_deref() != Some(*code)) else {
        return Ok(stored);
    };
    choose_unit(&stored, code)
        .await?
        .ok_or_else(|| invalid("court_ref", "Escolha uma comarca ou unidade do tribunal deste prazo."))
}

/// Recomputes the deadline with the confirmed trigger date and unit; fails if the fatal date moved since the preview.
async fn confirmed_recalculation(
    firm_id: i64,
    deadline: &Deadline,
    (trigger_date, court_ref): (Date, Option<&str>),
    confirmed_fatal_deadline: Date,
) -> laravel::Result<(DeadlineRequest, Calculation)> {
    let Some(mut request) = request_for(deadline) else {
        return Err(invalid(
            "decision",
            "Este prazo foi cadastrado sem os dados do cálculo; mantenha-o ou cancele-o e cadastre um novo.",
        ));
    };
    request.trigger_date = trigger_date;
    request.court = recalculation_court(request.court, court_ref).await?;

    // Same rule as the stored deadline; only what the lawyer confirmed changes (#24 engine).
    let mut calculation = calculate_or_invalid(firm_id, &request).await?;
    warn_counted_again(&mut calculation, &request, deadline).await?;
    if calculation.fatal_date != confirmed_fatal_deadline {
        return Err(invalid(
            "trigger_date",
            "O cálculo mudou desde a pré-visualização. Confira o novo prazo fatal e confirme novamente.",
        ));
    }
    Ok((request, calculation))
}

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
