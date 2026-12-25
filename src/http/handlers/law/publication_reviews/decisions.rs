use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::time::civil;

use super::show_path;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::publication_review::{ReviewAnswer, ReviewDecision};
use crate::models::{PublicationReview, PublicationReviewPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct ReviewDecisionInput {
    #[validate(required.message("Escolha uma decisão."))]
    pub decision: ReviewDecision,
    pub trigger_date: Option<civil::Date>,
    /// The fatal date shown in the preview; the server recomputes it and refuses a mismatch.
    pub confirmed_fatal_deadline: Option<civil::Date>,
    /// The court and unit of a recalculation (#430). Missing keeps the deadline's; the bare court means no unit.
    #[validate(max_length(40).message("Use no máximo :max caracteres."))]
    pub court_ref: Option<String>,
    #[validate(max_length(1000).message("Use no máximo :max caracteres."))]
    pub reason: Option<String>,
    /// The revision of the deadline when the page was opened; a recalculation or a cancellation needs it (#519).
    #[validate(max_length(64).message("Recarregue a página e tente de novo."))]
    pub seen_revision: Option<String>,
}

impl From<ReviewDecisionInput> for ReviewAnswer {
    fn from(input: ReviewDecisionInput) -> Self {
        Self {
            decision: input.decision,
            trigger_date: input.trigger_date,
            confirmed_fatal_deadline: input.confirmed_fatal_deadline,
            court_ref: input.court_ref,
            reason: input.reason,
            seen_revision: input.seen_revision,
        }
    }
}

/// Keeps, recalculates or cancels the flagged deadline. Other firms' reviews and sealed cases outside the user's
/// allow-list are 404; a decided review cannot be decided again.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<ReviewDecisionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let review = PublicationReview::find_visible(user.id, ctx.firm.id, id).await?;
    user.authorize(PublicationReviewPolicy::view, &review).await?;
    if !review.is_pending() {
        return Err(already_decided());
    }
    user.authorize(PublicationReviewPolicy::decide, &review).await?;

    let decision = input.decision;
    let review = review.decide(&user, input.into()).await?;

    let message = match decision {
        ReviewDecision::Keep => "Prazo mantido sem alterações.",
        ReviewDecision::Recalculate => "Prazo recalculado com a nova data do marco inicial.",
        ReviewDecision::Cancel => "Prazo cancelado.",
    };
    Ok(Redirect::to(show_path(review.id)).with("status", message))
}

fn already_decided() -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add("decision", "Esta revisão já foi decidida.");
    errors.into()
}
