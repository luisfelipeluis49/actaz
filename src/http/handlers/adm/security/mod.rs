use laravel::auth::{Auth, Authenticated};
use laravel::hash::Password;
use laravel::prelude::*;
use laravel::validation::{InvalidInput, ValidRequest};
use serde_json::json;

use crate::models::{User, record_activity};
use crate::services::security_hardening::{end_reset_link, validate_password_for_user_firms};

mod policy;
mod two_factor;

pub use policy::{UpdateSecurityPolicyInput, posture, show_policy, update_policy};
pub use two_factor::{
    ConfirmTwoFactorInput, DisableTwoFactorInput, StartTwoFactorInput, confirm_two_factor, disable_two_factor,
    show_two_factor, start_two_factor,
};

#[laravel::input]
#[validate(authenticated)]
pub struct ChangePasswordInput {
    #[validate(required.message("Informe sua senha atual."))]
    pub current_password: Password,
    #[validate(required.message("Informe a nova senha."))]
    pub new_password: Password,
}

pub async fn change_password(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<ChangePasswordInput>,
) -> laravel::Result<Redirect> {
    if auth.validate(&user.email, &input.current_password).await?.is_none() {
        let mut errors = InvalidInput::new();
        errors.add("current_password".to_string(), "Senha atual incorreta.".to_string());
        return Err(errors.into());
    }

    if let Err(msg) = validate_password_for_user_firms(user.id, input.new_password.as_str()).await? {
        let mut errors = InvalidInput::new();
        errors.add("new_password".to_string(), msg);
        return Err(errors.into());
    }

    // First, so that no link can replace the new password.
    end_reset_link(user.id).await?;
    // Ends the other sessions and remember cookies, and gives this device a new session for the new password.
    auth.update_password(&input.new_password).await?;

    record_activity(
        None,
        Some(user.id),
        "auth.password_changed",
        Some("User"),
        Some(user.id),
        json!({}),
    )
    .await?;

    Ok(Redirect::to("/seguranca/2fa").with("status", "Senha atualizada e demais sessões encerradas."))
}
