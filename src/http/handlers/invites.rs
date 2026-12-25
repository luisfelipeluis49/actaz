use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::http::handlers::auth as auth_handlers;
use crate::models::{Firm, User};
use crate::services::security_hardening::{
    REMEMBERED_BY, check_login_locked, clear_login_attempts, record_failed_login, user_has_enabled_2fa,
};
use crate::services::user_lifecycle;

#[laravel::input]
#[validate(anyone)]
pub struct NewAccountAcceptInput {
    #[validate(max_length(255))]
    pub name: Option<String>,
    #[validate(required, password, confirmed)]
    pub password: Password,
}

#[laravel::input]
#[validate(anyone)]
pub struct ExistingAccountAcceptInput {
    #[validate(required)]
    pub current_password: Password,
}

pub async fn show(Params(token): Params<String>, request: Request) -> laravel::Result<Response> {
    let pending = user_lifecycle::find_pending_invite_by_token(&token).await?;
    let current_user = request.user::<User>().await.ok().flatten();

    let (valid, firm_name, masked_email, invitee_name, is_existing_user, logged_in_as_invitee) = match pending {
        Some(membership) => {
            let firm = Firm::find_or_fail(membership.firm_id).await?;
            let user = User::find_or_fail(membership.user_id).await?;
            let existing = user_lifecycle::is_existing_account(&user).await?;
            let is_owner = current_user.as_ref().is_some_and(|u| u.id == user.id);
            (
                true,
                Some(firm.name),
                Some(user_lifecycle::mask_email(&user.email)),
                // The name the invitation was made with, to confirm or correct; never that of an existing account.
                (!existing).then_some(user.name),
                existing,
                is_owner,
            )
        }
        None => (false, None, None, None, false, false),
    };

    Ok(inertia::render(
        "Auth/AcceptInvite",
        props! {
            token => token,
            valid => valid,
            firm_name => firm_name,
            masked_email => masked_email,
            invitee_name => invitee_name,
            is_existing_user => is_existing_user,
            logged_in_as_invitee => logged_in_as_invitee,
        },
    )
    .without_ssr()
    .into_response()
    .with_header("cache-control", "private, no-store"))
}

/// An invitee who already has an account accepts while signed in as that account, or proves it with the password.
async fn accept_as_existing_user(
    auth: &Auth<User>,
    request: &Request,
    token: &str,
    membership: &crate::models::FirmUser,
    invitee: &User,
) -> laravel::Result<Redirect> {
    let current_user = request.user::<User>().await.ok().flatten();
    if current_user.as_ref().is_some_and(|u| u.id == invitee.id) {
        user_lifecycle::accept_existing_user_invite(token, invitee.id).await?;
        if let Ok(session) = request.session() {
            session.put("current_firm_id", membership.firm_id);
        }
        return Ok(Redirect::to("/erp").with("status", "Convite aceito! Novo escritório vinculado à sua conta."));
    }

    let verified = verify_invitee_password(auth, request, invitee).await?;
    user_lifecycle::accept_existing_user_invite(token, verified.id).await?;
    if user_has_enabled_2fa(verified.id).await? {
        auth_handlers::start_two_factor_challenge(request, &verified, Some(membership), false)?;
        return Ok(Redirect::to("/login/2fa"));
    }
    auth_handlers::complete_login(auth, request, verified, membership.firm_id, membership.id, false).await
}

/// Same gate as the login form: lockout, failed-attempt accounting and the check that the account is the invitee's.
async fn verify_invitee_password(auth: &Auth<User>, request: &Request, invitee: &User) -> laravel::Result<User> {
    let input: ExistingAccountAcceptInput = request.validate().await?;
    let client_ip = auth_handlers::request_client_ip(request);
    if check_login_locked(&invitee.email, &client_ip).await?.is_some() {
        invalid!(
            current_password => "Muitas tentativas de login sem sucesso. Sua conta foi temporariamente bloqueada por 15 minutos."
        );
    }
    let Some(verified) = auth.validate(&invitee.email, &input.current_password).await? else {
        let locked = record_failed_login(&invitee.email, &client_ip).await?;
        if locked {
            invalid!(
                current_password => "Muitas tentativas de login sem sucesso. Sua conta foi temporariamente bloqueada por 15 minutos."
            );
        }
        invalid!(current_password => "Senha atual incorreta. Autentique-se com sua conta existente para aceitar o convite.");
    };
    clear_login_attempts(&invitee.email, &client_ip).await?;
    if verified.id != invitee.id || verified.deleted_at.is_some() {
        invalid!(current_password => "As credenciais informadas não correspondem à conta convidada.");
    }
    Ok(verified)
}

pub async fn store(auth: Auth<User>, Params(token): Params<String>, request: Request) -> laravel::Result<Redirect> {
    let Some(membership) = user_lifecycle::find_pending_invite_by_token(&token).await? else {
        invalid!(token => "Este convite é inválido ou já expirou.");
    };
    let invitee = User::find_or_fail(membership.user_id).await?;
    let is_existing = user_lifecycle::is_existing_account(&invitee).await?;

    if is_existing {
        return accept_as_existing_user(&auth, &request, &token, &membership, &invitee).await;
    }

    let input: NewAccountAcceptInput = request.validate().await?;
    let user = user_lifecycle::accept_new_user_invite(&token, input.name.as_deref(), &input.password).await?;
    auth.login(&user).await?;
    if let Ok(session) = request.session() {
        session.forget(REMEMBERED_BY);
        session.put("current_firm_id", membership.firm_id);
    }
    Ok(Redirect::to("/erp").with("status", "Convite aceito! Bem-vindo ao escritório."))
}
