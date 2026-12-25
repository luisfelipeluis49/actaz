//! Assigning or reassigning the lawyer responsible for a deadline (#29).

use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline_workflow::find_visible;
use crate::models::{DeadlinePolicy, User};
use crate::services::deadline_workflow::assign;

#[laravel::input]
#[validate(authenticated)]
pub struct AssignmentInput {
    #[validate(required.message("Selecione o advogado responsável."))]
    pub assignee_id: i64,
    /// Put the person on the case's team in the same step (#519); only for a case that is not sealed.
    #[serde(default)]
    pub add_to_team: bool,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (deadline, legal_case) = find_visible(&user, ctx.firm.id, deadline_id).await?;
    user.authorize(DeadlinePolicy::work, &deadline).await?;
    let input = request.validate::<AssignmentInput>().await?;

    let deadline = assign(deadline, &legal_case, &user, input.assignee_id, input.add_to_team).await?;

    Ok(Redirect::to(format!("/erp/juridico/prazos/{}", deadline.id)).with("status", "Responsável atribuído."))
}
