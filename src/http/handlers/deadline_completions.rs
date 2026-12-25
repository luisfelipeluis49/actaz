//! The double-check that completes a deadline (#29). The path is the one #24 used for one-click completion; it now
//! goes through the workflow: only a `filed` deadline, reviewed by someone other than its filer, becomes cumprido.

use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline_workflow::find_visible;
use crate::models::{DeadlinePolicy, User};
use crate::services::deadline_workflow::approve;

#[laravel::input]
#[validate(authenticated)]
pub struct DoubleCheckInput {
    #[validate(accepted.message("Confirme que o comprovante corresponde a este prazo."))]
    pub proof_matches: bool,
    /// The proof on the screen (#519).
    pub proof_id: Option<i64>,
}

/// Approves the filing. Another firm's deadline, or one of a sealed case the user may not see, is a 404; without
/// `law.deadlines.double_check` it is a 403; the wrong status or the filer checking their own filing is a pt-BR
/// validation error.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (deadline, _) = find_visible(&user, ctx.firm.id, deadline_id).await?;
    user.authorize(DeadlinePolicy::double_check, &deadline).await?;
    let input = request.validate::<DoubleCheckInput>().await?;

    let deadline = approve(deadline, &user, input.proof_id).await?;

    Ok(Redirect::to(format!("/erp/juridico/prazos/{}", deadline.id))
        .with("status", "Conferência registrada: prazo cumprido."))
}
