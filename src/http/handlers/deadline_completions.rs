use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{Deadline, DeadlinePolicy, LegalCase, User};

/// Marks a deadline as complete (cumprido). Another firm's deadline, or one of a sealed case the user is not
/// authorised for (#28), is a 404.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;

    let Some(deadline) = Deadline::query()
        .filter(
            Deadline::id.eq(deadline_id)
                & Deadline::firm_id.eq(ctx.firm.id)
                & Deadline::legal_case_id.is_in(LegalCase::visible_ids(user.id, ctx.firm.id)),
        )
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    user.authorize(DeadlinePolicy::complete, &deadline).await?;
    deadline.mark_completed(&user).await?;

    Ok(Redirect::to("/erp/juridico/prazos").with("status", "Prazo marcado como cumprido."))
}
