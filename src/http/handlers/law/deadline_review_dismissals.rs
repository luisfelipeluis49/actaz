use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{DeadlineReview, DeadlineReviewPolicy, User};

/// Dismisses a recalculation proposal; the stored dates stay as they were. Same 404 as accepting it.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(review_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let review = DeadlineReview::find_visible(user.id, ctx.firm.id, review_id).await?;
    user.authorize(DeadlineReviewPolicy::resolve, &review).await?;

    review.dismiss(&user).await?;

    Ok(Redirect::to("/erp/juridico/prazos").with("status", "Revisão descartada; o prazo foi mantido."))
}
