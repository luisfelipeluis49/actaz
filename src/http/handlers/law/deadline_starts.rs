//! The assignee starts working on a deadline (#29).

use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline_workflow::find_visible;
use crate::models::{DeadlinePolicy, User};
use crate::services::deadline_workflow::start;

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (deadline, _) = find_visible(&user, ctx.firm.id, deadline_id).await?;
    user.authorize(DeadlinePolicy::work, &deadline).await?;

    let deadline = start(deadline, &user).await?;

    Ok(Redirect::to(format!("/erp/juridico/prazos/{}", deadline.id)).with("status", "Trabalho iniciado."))
}
