//! Returning a filed deadline to work after the double-check finds a problem (#29).

use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline_workflow::find_visible;
use crate::models::{DeadlinePolicy, User};
use crate::services::deadline_workflow::return_to_work;

#[laravel::input]
#[validate(authenticated)]
pub struct ReturnInput {
    #[validate(
        required.message("Informe o motivo da devolução."),
        min_length(5).message("Descreva o motivo com pelo menos :min caracteres."),
        max_length(1000).message("Use no máximo :max caracteres.")
    )]
    pub reason: String,
    /// The proof on the screen (#519).
    pub proof_id: Option<i64>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (deadline, _) = find_visible(&user, ctx.firm.id, deadline_id).await?;
    user.authorize(DeadlinePolicy::double_check, &deadline).await?;
    let input = request.validate::<ReturnInput>().await?;

    let deadline = return_to_work(deadline, &user, input.proof_id, input.reason.trim().to_string()).await?;

    Ok(Redirect::to(format!("/erp/juridico/prazos/{}", deadline.id))
        .with("status", "Protocolo devolvido para correção."))
}
