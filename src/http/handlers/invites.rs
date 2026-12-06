use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, props};
use laravel::prelude::*;

use crate::models::{Firm, User};
use crate::services::user_lifecycle;

#[laravel::input]
#[validate(anyone)]
pub struct AcceptInviteInput {
    #[validate(max_length(255))]
    pub name: Option<String>,
    #[validate(required, password, confirmed)]
    pub password: Password,
}

pub async fn show(Params(token): Params<String>) -> laravel::Result<Response> {
    let pending = user_lifecycle::find_pending_invite_by_token(&token).await?;
    let (valid, firm_name, invitee_name, invitee_email) = match pending {
        Some(membership) => {
            let firm = Firm::find_or_fail(membership.firm_id).await?;
            let user = User::find_or_fail(membership.user_id).await?;
            (true, Some(firm.name), Some(user.name), Some(user.email))
        }
        None => (false, None, None, None),
    };

    Ok(inertia::render(
        "Auth/AcceptInvite",
        props! {
            token => token,
            valid => valid,
            firm_name => firm_name,
            invitee_name => invitee_name,
            invitee_email => invitee_email,
        },
    )
    .without_ssr()
    .into_response()
    .with_header("cache-control", "private, no-store"))
}

pub async fn store(
    auth: Auth<User>,
    Params(token): Params<String>,
    Valid(input): Valid<AcceptInviteInput>,
) -> laravel::Result<Redirect> {
    let user = user_lifecycle::accept_invite(&token, input.name.as_deref(), &input.password).await?;
    auth.login(&user).await?;
    Ok(Redirect::to("/erp").with("status", "Convite aceito! Bem-vindo ao escritório."))
}
