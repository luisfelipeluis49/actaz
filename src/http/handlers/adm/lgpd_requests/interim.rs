//! An answer to a deletion request that still waits for its decision.

use laravel::auth::Authenticated;
use laravel::prelude::*;

use super::{ADM_LGPD_PATH, load_request};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{DataSubjectRequestPolicy, User};
use crate::services::lgpd_requests;
use crate::support::lenient_encrypted::NotThePlaceholder;

#[laravel::input]
#[validate(authenticated)]
pub struct InterimResponseInput {
    #[validate(required)]
    pub expected_revision: i64,
    #[validate(required.message("Escreva a resposta provisória."), max_length(5000), NotThePlaceholder)]
    pub interim_text: String,
}

pub async fn send_interim_response(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<InterimResponseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let req = load_request(ctx.firm.id, id).await?;
    user.authorize(DataSubjectRequestPolicy::manage, &req).await?;
    lgpd_requests::send_interim_response(ctx.firm.id, id, user.id, input.expected_revision, &input.interim_text)
        .await?;
    Ok(Redirect::to(format!("{ADM_LGPD_PATH}/{id}")).with(
        "status",
        "Resposta provisória registrada. O pedido continua aberto até a decisão e a resposta final.",
    ))
}
