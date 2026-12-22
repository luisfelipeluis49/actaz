use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{DeadlineReview, DeadlineReviewPolicy, User};

/// Accepts a recalculated fatal date proposed after a calendar change (#25). A review of another firm or of a case
/// the user may not see is 404 (#399).
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(review_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let review = DeadlineReview::find_visible(user.id, ctx.firm.id, review_id).await?;
    user.authorize(DeadlineReviewPolicy::resolve, &review).await?;

    review.accept(&user).await?;

    Ok(Redirect::to("/erp/juridico/prazos").with("status", "Novo prazo fatal aplicado."))
}
