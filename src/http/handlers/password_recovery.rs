//! The pages of "Esqueci minha senha" (#519, ADR 0062). The rules are in `services::password_recovery`.

use laravel::auth::{Auth, Passwords};
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::task;
use laravel::validation::{ValidRequest, invalid};

use crate::http::links::FirmAddresses;
use crate::http::middleware::resolve_firm::resolve_public_firm;
use crate::models::User;
use crate::services::mail_delivery::mail_goes_to_the_log;
use crate::services::password_recovery::{self, NewPassword, normalize_email};

const ASKED: &str = "Se houver uma conta ativa com este e-mail, enviaremos um link para redefinir a senha. Confira \
                     também a pasta de spam. Se nada chegar em alguns minutos, peça de novo.";

#[laravel::input]
#[validate(anyone)]
pub struct ForgotPasswordInput {
    #[validate(
        required.message("Informe o seu e-mail."),
        email.message("Informe um e-mail válido."),
        max_length(255).message("Informe um e-mail válido.")
    )]
    pub email: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ResetPasswordInput {
    #[validate(required, max_length(255))]
    pub email: String,
    #[validate(required, max_length(255))]
    pub token: String,
    #[validate(
        required.message("Informe a nova senha."),
        password.message("A senha deve ter de 8 a 72 caracteres."),
        confirmed.message("As duas senhas não são iguais.")
    )]
    pub password: Password,
}

pub async fn show_request() -> Page {
    private_page("Auth/ForgotPassword")
}

/// The link is in the part of the address behind the `#`, which no browser sends. So this page is the same for
/// everybody, and opening it, as mail scanners do, uses nothing up.
pub async fn show_reset() -> Page {
    private_page("Auth/ResetPassword")
}

/// `same-origin`: another site learns nothing, and an error on the form still finds its way back to this page when the
/// person has a second tab open.
fn private_page(component: &'static str) -> Page {
    inertia::render(component, props! {})
        .without_ssr()
        .encrypt_history(true)
        .with_header("cache-control", "private, no-store")
        .with_header("referrer-policy", "same-origin")
}

/// The answer is the same for every address. The search for an account runs after it, so the time is the same too.
pub async fn send_link(
    passwords: Passwords<User>,
    input: ValidRequest<ForgotPasswordInput>,
) -> laravel::Result<Redirect> {
    if mail_goes_to_the_log(&laravel::config()) {
        invalid!(email => "Este servidor não está configurado para enviar e-mails. Avise o responsável pelo sistema.");
    }
    let email = normalize_email(&input.email);
    let addresses = FirmAddresses::of(input.request());
    let host_firm_id = resolve_public_firm(input.request()).await?.map(|firm| firm.id);
    if password_recovery::may_ask(&email).await? {
        task::background(async move {
            let address_of = |firm: &_| addresses.of_firm(firm);
            password_recovery::send_link(&passwords, &email, host_firm_id, address_of).await
        })?;
    }
    Ok(Redirect::to("/esqueci-senha").with("status", ASKED))
}

pub async fn reset(
    passwords: Passwords<User>,
    auth: Auth<User>,
    input: ValidRequest<ResetPasswordInput>,
) -> laravel::Result<Redirect> {
    let email = normalize_email(&input.email);
    let new = NewPassword {
        email: &email,
        token: &input.token,
        password: &input.password,
    };
    password_recovery::reset(&passwords, new).await?;
    // Whoever was signed in here before, this browser starts again with the new password. Their remember cookie goes
    // too, or it would sign them in again; their other devices stay as they are.
    auth.logout_current_device().await?;
    inertia::clear_history()?;
    Ok(Redirect::to("/login").with("status", "Senha alterada. Entre com a nova senha."))
}
