//! An administrator switches off the second factor of a member who lost it (#519, ADR 0062).

use laravel::auth::{Auth, Authenticated};
use laravel::hash::Password;
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};

use crate::http::handlers::auth::request_client_ip;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FirmUserPolicy, User};
use crate::services::security_hardening::{
    TwoFactorVerifyOutcome, check_login_locked, clear_login_attempts, record_failed_login, user_has_enabled_2fa,
    verify_two_factor,
};
use crate::services::two_factor_reset::{find_target, reset_by_administrator};

const LOCKED: &str = "Muitas tentativas sem sucesso. Tente de novo em 15 minutos.";

#[laravel::input]
#[validate(authenticated)]
pub struct ResetTwoFactorInput {
    #[validate(
        required.message("Informe o motivo."),
        max_length(500).message("Use no máximo :max caracteres.")
    )]
    pub reason: String,
    #[validate(required.message("Informe a sua senha."))]
    pub current_password: Password,
    /// The administrator's own code, when they use the second factor themselves.
    #[validate(max_length(32).message("Código inválido."))]
    pub code: Option<String>,
}

pub async fn reset_two_factor(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
    input: ValidRequest<ResetTwoFactorInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;
    find_target(ctx.firm.id, user.id, member_id).await?;

    let client_ip = request_client_ip(input.request());
    confirm_password(&auth, &user, &input.current_password, &client_ip).await?;
    confirm_code(&user, input.code.as_deref()).await?;
    reset_by_administrator(&ctx.firm, &user, member_id, &input.reason).await?;

    Ok(Redirect::to("/adm/users").with(
        "status",
        "Verificação em duas etapas desativada. A pessoa foi desconectada e avisada por e-mail.",
    ))
}

/// Counts failures like the login form, so an open session is no way to guess the password.
async fn confirm_password(auth: &Auth<User>, user: &User, password: &Password, client_ip: &str) -> laravel::Result<()> {
    if check_login_locked(&user.email, client_ip).await?.is_some() {
        invalid!(current_password => LOCKED);
    }
    if auth.validate(&user.email, password).await?.is_none() {
        if record_failed_login(&user.email, client_ip).await? {
            invalid!(current_password => LOCKED);
        }
        invalid!(current_password => "Senha incorreta.");
    }
    clear_login_attempts(&user.email, client_ip).await
}

/// Accepts a code of the app or a recovery code. It is the last check, because a code works only once.
async fn confirm_code(user: &User, code: Option<&str>) -> laravel::Result<()> {
    if !user_has_enabled_2fa(user.id).await? {
        return Ok(());
    }
    match verify_two_factor(user.id, code, code).await? {
        TwoFactorVerifyOutcome::Verified => Ok(()),
        TwoFactorVerifyOutcome::Locked => invalid!(code => LOCKED),
        TwoFactorVerifyOutcome::Invalid => invalid!(code => "Informe um código válido do seu aplicativo autenticador."),
    }
}
