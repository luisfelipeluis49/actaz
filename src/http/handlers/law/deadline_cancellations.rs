//! Cancelling a deadline that should not exist (#519). Nothing is erased: the row and its history stay.

use laravel::auth::Authenticated;
use laravel::prelude::*;

use super::deadline_corrections::ChangeReasonInput;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline_workflow::find_visible;
use crate::models::{DeadlinePolicy, User};
use crate::services::deadline_changes::{Seen, cancel};

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (deadline, legal_case) = find_visible(&user, ctx.firm.id, deadline_id).await?;
    user.authorize(DeadlinePolicy::change, &deadline).await?;
    let change = request.validate::<ChangeReasonInput>().await?;

    let seen = Seen {
        deadline_id: deadline.id,
        fatal_deadline: change.current_fatal_deadline,
    };
    let deadline = Box::pin(cancel(&legal_case, &user, seen, change.reason.trim())).await?;

    Ok(Redirect::to(format!("/erp/juridico/prazos/{}", deadline.id)).with("status", "Prazo cancelado."))
}
