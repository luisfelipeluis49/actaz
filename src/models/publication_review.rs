//! Reviews of deadlines whose source publication was cancelled or changed (#91, ADR 0016,
//! `docs/domain/publication-reviews.md`).
//!
//! The import (#27) only *flags* derived deadlines. A lawyer with `law.cases.manage` decides: keep, recalculate
//! through the #24 engine with a trigger date they confirm, or cancel. A fatal date is never changed without that
//! decision, and every step is logged in `activity_log` with ids and dates only (sealed cases, #28).

use std::collections::HashMap;

use laravel::auth::policy;
use laravel::db::Builder;
use laravel::model::{create, model, update};
use laravel::prelude::Enum;
use laravel::time::{Timestamp, civil::Date};
use laravel::validation::InvalidInput;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::models::deadline::{calculate_or_invalid, request_for};
use crate::models::deadline_review::supersede_pending;
use crate::models::{Deadline, FirmUser, LegalCase, Publication, PublicationDeadline, User, record_activity};
use crate::support::deadlines::{Calculation, DeadlineRequest, TriggerKind};

/// The source cancelled the publication (`ativo = false`, `data_cancelamento` or `motivo_cancelamento`).
pub const KIND_CANCELLED: &str = "cancelled";
/// The source changed the publication's content (a new `content_sha256`).
pub const KIND_CHANGED: &str = "changed";

pub const STATUS_PENDING: &str = "pending";
pub const STATUS_KEPT: &str = "kept";
pub const STATUS_RECALCULATED: &str = "recalculated";
pub const STATUS_CANCELLED: &str = "cancelled";

const DEADLINE_SUBJECT: &str = "deadline";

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

    /// Applies the decision and logs it. `trigger_date` and `confirmed_fatal_deadline` are required to recalculate
    /// (the fatal date the user saw in the preview); `reason` is required to cancel.
    pub async fn decide(
        self,
        actor: &User,
        decision: ReviewDecision,
        trigger_date: Option<Date>,
        confirmed_fatal_deadline: Option<Date>,
        reason: Option<String>,
    ) -> laravel::Result<PublicationReview> {
        if !self.is_pending() {
            return Err(invalid("decision", "Esta revisão já foi decidida."));
        }
        let reason = reason.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());

        match decision {
            ReviewDecision::Keep => self.keep(actor, reason).await,
            ReviewDecision::Recalculate => {
                let Some(trigger_date) = trigger_date else {
                    return Err(invalid("trigger_date", "Informe a data do marco inicial."));
                };
                let Some(confirmed) = confirmed_fatal_deadline else {
                    return Err(invalid(
                        "trigger_date",
                        "Confira o novo prazo fatal calculado antes de salvar.",
                    ));
                };
                self.recalculate(actor, trigger_date, confirmed, reason).await
            }
            ReviewDecision::Cancel => {
                let Some(reason) = reason else {
                    return Err(invalid("reason", "Informe o motivo do cancelamento do prazo."));
                };
                self.cancel(actor, reason).await
            }
        }
    }

    async fn keep(mut self, actor: &User, reason: Option<String>) -> laravel::Result<PublicationReview> {
        let deadline = self.deadline().await?;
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
        trigger_date: Date,
        confirmed_fatal_deadline: Date,
        reason: Option<String>,
    ) -> laravel::Result<PublicationReview> {
        let mut deadline = self.open_deadline().await?;
        let (request, calculation) =
            confirmed_recalculation(self.firm_id, &deadline, trigger_date, confirmed_fatal_deadline).await?;

        let previous_fatal = deadline.fatal_deadline;
        update!(deadline {
            trigger_date: Some(trigger_date),
            availability_date: (request.trigger_kind == TriggerKind::Availability)
                .then_some(trigger_date)
                .or(deadline.availability_date),
            publication_date: calculation.publication_date,
            soft_deadline: calculation.soft_date,
            fatal_deadline: calculation.fatal_date,
            calculation: Some(serde_json::to_value(&calculation)?),
        })
        .await?;
        // A pending #25 proposal was computed from the old trigger date, so it no longer applies...
        supersede_pending(deadline.id).await?;
        self.resolve(
            STATUS_RECALCULATED,
            actor,
            reason,
            Some(calculation.fatal_date),
            Some(trigger_date),
        )
        .await?;
        self.log_recalculation(actor, &deadline, previous_fatal, trigger_date, &calculation)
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
                "previous_fatal_deadline": previous_fatal,
                "fatal_deadline": deadline.fatal_deadline,
                "soft_deadline": deadline.soft_deadline,
                "rule_version": calculation.rule_version,
            }),
        )
        .await?;
        Ok(())
    }

    async fn cancel(mut self, actor: &User, reason: String) -> laravel::Result<PublicationReview> {
        let mut deadline = self.open_deadline().await?;

        update!(deadline {
            cancelled_at: Some(laravel::now().timestamp()),
            cancelled_by_id: Some(actor.id),
            cancellation_reason: Some(reason.clone()),
        })
        .await?;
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

    /// The deadline, if still open. Recalculating or cancelling a deadline closed in the meantime is refused.
    async fn open_deadline(&self) -> laravel::Result<Deadline> {
        let deadline = self.deadline().await?;
        if deadline.completed_at.is_some() || deadline.cancelled_at.is_some() {
            return Err(invalid(
                "decision",
                "O prazo já foi encerrado; só é possível mantê-lo como está.",
            ));
        }
        Ok(deadline)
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

/// Flags every open deadline created from `publication` after the source cancelled it or changed its content.
/// Called by the import (`refresh`) with the hash the row had before the change. System-level: no user, so it sees
/// every case of the firm; nothing here is shown to anyone. Returns the number of reviews opened or updated.
pub async fn flag_derived_deadlines(
    publication: &Publication,
    previous_sha256: &str,
    cancelled: bool,
) -> laravel::Result<usize> {
    let deadline_ids: Vec<i64> = PublicationDeadline::query()
        .filter(
            PublicationDeadline::firm_id.eq(publication.firm_id)
                & PublicationDeadline::publication_id.eq(publication.id),
        )
        .get()
        .await?
        .into_iter()
        .map(|link| link.deadline_id)
        .collect();
    if deadline_ids.is_empty() {
        return Ok(0);
    }

    let open_deadlines = Deadline::query()
        .filter(
            Deadline::firm_id.eq(publication.firm_id)
                & Deadline::id.is_in(&deadline_ids)
                & Deadline::completed_at.is_null()
                & Deadline::cancelled_at.is_null(),
        )
        .order_by(Deadline::id.asc())
        .get()
        .await?;

    let kind = if cancelled { KIND_CANCELLED } else { KIND_CHANGED };
    let mut flagged = 0;
    for deadline in open_deadlines {
        flag(publication, &deadline, previous_sha256, kind).await?;
        flagged += 1;
    }

    Ok(flagged)
}

async fn flag(
    publication: &Publication,
    deadline: &Deadline,
    previous_sha256: &str,
    kind: &str,
) -> laravel::Result<()> {
    let pending = PublicationReview::query()
        .filter(PublicationReview::deadline_id.eq(deadline.id) & PublicationReview::status.eq(STATUS_PENDING))
        .first()
        .await?;

    let (review, action) = match pending {
        Some(review) => (
            refresh_pending_review(review, publication, kind).await?,
            "deadline.publication_review_updated",
        ),
        None => (
            open_review(publication, deadline, previous_sha256, kind).await?,
            "deadline.publication_review_opened",
        ),
    };

    record_activity(
        Some(deadline.firm_id),
        None,
        action,
        Some(DEADLINE_SUBJECT),
        Some(deadline.id),
        json!({
            "review_id": review.id,
            "publication_id": publication.id,
            "kind": review.kind,
            "fatal_deadline": deadline.fatal_deadline,
        }),
    )
    .await?;

    Ok(())
}

/// Updates an open review in place; a cancellation outranks a content change, and the original "before" hash is kept.
async fn refresh_pending_review(
    mut review: PublicationReview,
    publication: &Publication,
    kind: &str,
) -> laravel::Result<PublicationReview> {
    let kind = if review.kind == KIND_CANCELLED {
        KIND_CANCELLED
    } else {
        kind
    };
    update!(review {
        kind: kind.to_string(),
        publication_id: publication.id,
        current_sha256: publication.content_sha256.clone(),
    })
    .await?;
    Ok(review)
}

async fn open_review(
    publication: &Publication,
    deadline: &Deadline,
    previous_sha256: &str,
    kind: &str,
) -> laravel::Result<PublicationReview> {
    let review = create!(PublicationReview {
        firm_id: deadline.firm_id,
        publication_id: publication.id,
        deadline_id: deadline.id,
        kind: kind.to_string(),
        status: STATUS_PENDING.to_string(),
        previous_sha256: previous_sha256.to_string(),
        current_sha256: publication.content_sha256.clone(),
        fatal_deadline_before: deadline.fatal_deadline,
    })
    .await?;
    Ok(review)
}

/// Recomputes the deadline with the confirmed trigger date; fails if the fatal date moved since the preview.
async fn confirmed_recalculation(
    firm_id: i64,
    deadline: &Deadline,
    trigger_date: Date,
    confirmed_fatal_deadline: Date,
) -> laravel::Result<(DeadlineRequest, Calculation)> {
    let Some(mut request) = request_for(deadline) else {
        return Err(invalid(
            "decision",
            "Este prazo foi cadastrado sem os dados do cálculo; mantenha-o ou cancele-o e cadastre um novo.",
        ));
    };
    request.trigger_date = trigger_date;

    // Same rule as the stored deadline; only the trigger date the lawyer confirmed changes (#24 engine)...
    let calculation = calculate_or_invalid(firm_id, &request).await?;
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
