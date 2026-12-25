use laravel::auth::{Auth, Authenticated};
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};
use serde_json::json;

use crate::events::UserLoggedIn;
use crate::http::handlers::erp;
use crate::http::middleware::resolve_firm::resolve_public_firm;
use crate::models::{FirmUser, User, record_activity};
use crate::services::security_hardening::{
    PENDING_PASSWORD, REMEMBERED_BY, TwoFactorVerifyOutcome, check_login_locked, clear_login_attempts,
    end_all_sessions, note_password, password_changed_since, record_failed_login, requires_two_factor_enrolment,
    user_has_enabled_2fa, verify_two_factor,
};
use crate::services::user_lifecycle::{membership_to_enter, why_no_access};
use crate::support::validation::field_error;

#[laravel::input]
#[validate(anyone)]
pub struct LoginInput {
    #[validate(required, email)]
    pub email: String,
    #[validate(required)]
    pub password: Password,
    pub remember: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct TwoFactorChallengeInput {
    #[validate(max_length(16))]
    pub code: Option<String>,
    #[validate(max_length(32))]
    pub recovery_code: Option<String>,
}

#[laravel::auth::page(login)]
pub async fn show_login(request: Request) -> laravel::Result<Page> {
    // The login page answers on every host that ActaZ serves, but only the host of a firm has a client portal.
    let has_portal = resolve_public_firm(&request).await?.is_some();
    Ok(inertia::render("Auth/Login", props! { has_portal }).without_ssr())
}

/// Checks the lockout and the credentials; failed attempts are counted and audited.
async fn authenticate(auth: &Auth<User>, email: &str, password: &Password, client_ip: &str) -> laravel::Result<User> {
    if check_login_locked(email, client_ip).await?.is_some() {
        invalid!(
            email => "Muitas tentativas de login sem sucesso. Sua conta foi temporariamente bloqueada por 15 minutos."
        );
    }

    let Some(user) = auth.validate(email, password).await? else {
        let locked = record_failed_login(email, client_ip).await?;
        let _ = record_activity(
            None,
            None,
            "auth.login_failed",
            Some("auth"),
            None,
            json!({ "locked": locked }),
        )
        .await;
        if locked {
            invalid!(
                email => "Muitas tentativas de login sem sucesso. Sua conta foi temporariamente bloqueada por 15 minutos."
            );
        }
        invalid!(email => "Essas credenciais não correspondem aos nossos registros.");
    };
    Ok(user)
}

pub async fn login(auth: Auth<User>, input: ValidRequest<LoginInput>) -> laravel::Result<Redirect> {
    let client_ip = request_client_ip(input.request());
    let user = authenticate(&auth, &input.email, &input.password, &client_ip).await?;
    clear_login_attempts(&input.email, &client_ip).await?;

    let membership = membership_to_enter(&user, None).await?;
    // Without a membership as well: what happened to the access is only for the person with both factors.
    if user_has_enabled_2fa(user.id).await? {
        let remember = input.remember.unwrap_or(false);
        start_two_factor_challenge(input.request(), &user, membership.as_ref(), remember)?;
        return Ok(Redirect::to("/login/2fa"));
    }
    let Some(membership) = membership else {
        return Err(field_error("email", why_no_access(&user).await?));
    };

    complete_login(
        &auth,
        input.request(),
        user,
        membership.firm_id,
        membership.id,
        input.remember.unwrap_or(false),
    )
    .await
}

/// Client address used to key the login lockout.
pub(crate) fn request_client_ip(request: &Request) -> String {
    request.ip().to_string()
}

/// Parks a password-verified user in the session until they pass the 2FA challenge. The session gets a new id, so an id
/// from before the password is worth nothing.
pub(crate) fn start_two_factor_challenge(
    request: &Request,
    user: &User,
    membership: Option<&FirmUser>,
    remember: bool,
) -> laravel::Result<()> {
    let session = request.session()?;
    session.regenerate()?;
    let now_secs = laravel::now().timestamp().as_second();
    session.put("pending_2fa_user_id", user.id);
    session.put("pending_2fa_firm_id", membership.map(|membership| membership.firm_id));
    session.put("pending_2fa_remember", remember);
    session.put("pending_2fa_expires_at", now_secs + 600);
    note_password(session, user);
    Ok(())
}

pub async fn show_two_factor_challenge(request: Request) -> laravel::Result<Response> {
    let pending_user_id = request.session().ok().and_then(|s| s.get::<i64>("pending_2fa_user_id"));
    if pending_user_id.is_none() {
        return Ok(Redirect::to("/login").into_response());
    }
    Ok(inertia::render("Auth/TwoFactorChallenge", props! {})
        .without_ssr()
        .encrypt_history(true)
        .with_header("cache-control", "private, no-store")
        .into_response())
}

async fn check_two_factor_code(user_id: i64, input: &TwoFactorChallengeInput) -> laravel::Result<()> {
    let has_code = input.code.as_deref().is_some_and(|c| !c.trim().is_empty());
    let has_recovery = input.recovery_code.as_deref().is_some_and(|c| !c.trim().is_empty());
    if !has_code && !has_recovery {
        invalid!(code => "Informe o código do aplicativo autenticador ou um código de recuperação.");
    }

    match verify_two_factor(user_id, input.code.as_deref(), input.recovery_code.as_deref()).await? {
        TwoFactorVerifyOutcome::Verified => {}
        TwoFactorVerifyOutcome::Locked => {
            invalid!(
                code => "Muitas tentativas inválidas de 2FA. Aguarde 15 minutos antes de tentar novamente."
            );
        }
        TwoFactorVerifyOutcome::Invalid => {
            invalid!(code => "Código de verificação ou código de recuperação inválido.");
        }
    }
    Ok(())
}

pub async fn verify_two_factor_challenge(
    auth: Auth<User>,
    input: ValidRequest<TwoFactorChallengeInput>,
) -> laravel::Result<Redirect> {
    let session = input.request().session()?;
    let Some(user_id) = session.get::<i64>("pending_2fa_user_id") else {
        return Ok(Redirect::to("/login"));
    };
    let expires_at = session.get::<i64>("pending_2fa_expires_at").unwrap_or(0);
    if laravel::now().timestamp().as_second() > expires_at {
        clear_pending_2fa(session);
        // As a status: the page of the code sends a login that no longer waits to `/login`, which would lose an error.
        return Ok(Redirect::to("/login").with("status", "O tempo para digitar o código acabou. Entre novamente."));
    }

    let firm_id = session.get::<i64>("pending_2fa_firm_id");
    let remember = session.get::<bool>("pending_2fa_remember").unwrap_or(false);

    let Some(user) = User::find(user_id).await? else {
        clear_pending_2fa(session);
        return Ok(Redirect::to("/login"));
    };
    // Before the code is checked, so that a refused login does not use up a recovery code.
    if password_changed_since(session, &user) {
        clear_pending_2fa(session);
        return Ok(Redirect::to("/login").with("status", "A senha desta conta foi alterada. Entre novamente."));
    }

    check_two_factor_code(user_id, &input).await?;
    clear_pending_2fa(session);
    enter_after_code(&auth, input.request(), user, (firm_id, remember)).await
}

/// `user` is the one of the password check: if the password changes from here on, the new session does not match it and
/// ends.
async fn enter_after_code(
    auth: &Auth<User>,
    request: &Request,
    user: User,
    (firm_id, remember): (Option<i64>, bool),
) -> laravel::Result<Redirect> {
    // Asked again here: the access may have ended while the login waited for its code.
    let Some(membership) = membership_to_enter(&user, firm_id).await? else {
        return Ok(Redirect::to("/login").with("status", why_no_access(&user).await?));
    };
    complete_login(auth, request, user, membership.firm_id, membership.id, remember).await
}

pub(crate) async fn complete_login(
    auth: &Auth<User>,
    request: &Request,
    user: User,
    firm_id: i64,
    membership_id: i64,
    remember: bool,
) -> laravel::Result<Redirect> {
    auth.login(&user).remember(remember).await?;
    let now = laravel::now();
    let now_secs = now.timestamp().as_second();
    if let Ok(session) = request.session() {
        session.forget(REMEMBERED_BY);
        session.put("current_firm_id", firm_id);
        session.put("session_started_at", now_secs);
        session.put("session_last_activity_at", now_secs);
    }

    let _ = db::query!("UPDATE firm_user SET last_accessed_at = {now} WHERE id = {membership_id} AND status = 'ativo'")
        .update()
        .await;

    UserLoggedIn {
        firm_id: Some(firm_id),
        user_id: user.id,
    }
    .dispatch()
    .await?;

    if requires_two_factor_enrolment(user.id, firm_id).await? {
        return Ok(Redirect::to("/seguranca/2fa").with(
            "status",
            "A política do escritório exige a ativação da autenticação em duas etapas (2FA).",
        ));
    }

    Ok(Redirect::intended(erp::dashboard, ()))
}

fn clear_pending_2fa(session: &laravel::session::Session) {
    session.forget("pending_2fa_user_id");
    session.forget("pending_2fa_firm_id");
    session.forget("pending_2fa_remember");
    session.forget("pending_2fa_expires_at");
    session.forget(PENDING_PASSWORD);
}

pub async fn logout(auth: Auth<User>) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia::clear_history()?;

    Ok(Redirect::to("/login"))
}

/// Ends every session and remember cookie of the person, this device included, like the button of the client portal.
pub async fn logout_everywhere(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
) -> laravel::Result<Redirect> {
    end_all_sessions(user.id).await?;
    record_activity(
        None,
        Some(user.id),
        "auth.logout_everywhere",
        Some("User"),
        Some(user.id),
        json!({}),
    )
    .await?;
    auth.logout().await?;
    inertia::clear_history()?;

    Ok(Redirect::to("/login").with("status", "Você saiu de todos os dispositivos."))
}
