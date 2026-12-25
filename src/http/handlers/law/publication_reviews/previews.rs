use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::time::civil;
use serde_json::{Value, json};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline::{calendar_for, request_for};
use crate::models::deadline_kind_check::warn_counted_again;
use crate::models::publication_review::recalculation_court;
use crate::models::{Deadline, PublicationReview, PublicationReviewPolicy, User};
use crate::support::deadlines::DeadlineRequest;
use crate::support::legal_notes::shown_calculation;

#[laravel::query]
pub struct ReviewPreviewQuery {
    pub trigger_date: Option<civil::Date>,
    pub court_ref: Option<String>,
}

/// The engine's new dates for a recalculation: the deadline's stored rule with the trigger date being confirmed.
/// Read-only; the decision endpoint recomputes and refuses to save a date the user did not see.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Query(query): Query<ReviewPreviewQuery>,
) -> laravel::Result<Json<Value>> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let review = PublicationReview::find_visible(user.id, ctx.firm.id, id).await?;
    user.authorize(PublicationReviewPolicy::decide, &review).await?;

    let Some(trigger_date) = query.trigger_date else {
        return Ok(Json(json!({ "ready": false })));
    };
    let deadline = review.deadline().await?;
    let Some(mut request) = request_for(&deadline) else {
        return Ok(Json(json!({
            "ready": true,
            "error": "Este prazo foi cadastrado sem os dados do cálculo.",
        })));
    };
    request.trigger_date = trigger_date;
    request.court = recalculation_court(request.court, query.court_ref.as_deref()).await?;

    counted(&deadline, &request).await.map(Json)
}

async fn counted(deadline: &Deadline, request: &DeadlineRequest) -> laravel::Result<Value> {
    // Loaded from the request, so a portal trigger (#103, F3) or a backward deadline (#103, F4) gets its days too.
    let calendar = calendar_for(deadline.firm_id, request).await?;
    // What the new date would replace now: somebody may have changed the deadline since the page was opened (#519).
    let current = json!({
        "fatal_deadline": deadline.fatal_deadline,
        "hand_basis": deadline.hand_basis,
        "revision": deadline.revision(),
    });
    Ok(match calendar.calculate(request) {
        Ok(mut calculation) => {
            warn_counted_again(&mut calculation, request, deadline).await?;
            json!({
                "ready": true,
                "current": current,
                "calculation": shown_calculation(serde_json::to_value(calculation)?),
            })
        }
        Err(error) => json!({ "ready": true, "error": error.to_string() }),
    })
}
