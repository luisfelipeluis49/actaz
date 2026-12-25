//! The new password that a link sets, and everything that ends with the old one.

use std::time::{Duration, Instant};

use laravel::auth::Passwords;
use laravel::db;
use laravel::hash::Password;
use serde_json::json;

use crate::mail::PasswordChangedMail;
use crate::models::{FirmUser, User, record_activity};
use crate::services::mail_outbox::{self, CATEGORY_PASSWORD_CHANGED, DeliverMailOutbox, NewOutboxMail};
use crate::services::security_hardening::{
    clear_login_attempts_of_account, end_all_sessions, validate_password_for_user_firms,
};
use crate::support::timing::answer_not_before;
use crate::support::validation::field_error;

/// A refused link takes this long, so that the time does not tell whether the address has an account.
const REFUSAL_TIME: Duration = Duration::from_millis(250);

const REFUSED: &str = "Este link não vale mais. Peça um novo link para redefinir a senha.";

/// What the reset page sends.
pub struct NewPassword<'a> {
    pub email: &'a str,
    pub token: &'a str,
    pub password: &'a Password,
}

/// Sets the password if the link still works and the person is still an active member.
///
/// Every session, remember cookie and login that waits for its code ends. The second factor stays on, so the next login
/// asks for it. Nobody is signed in here.
pub async fn reset(passwords: &Passwords<User>, new: NewPassword<'_>) -> laravel::Result<()> {
    let started = Instant::now();
    let Some((user, membership)) = owner_of_link(passwords, &new).await? else {
        answer_not_before(started, REFUSAL_TIME).await;
        return Err(refused());
    };
    // Only now: before the token was checked, the rules of the firm would tell that the account exists.
    if let Err(message) = validate_password_for_user_firms(user.id, new.password.as_str()).await? {
        return Err(field_error("password", &message));
    }
    // Of two requests with the same link, the broker lets one through.
    let user = passwords
        .reset(new.email, new.token, new.password)
        .await
        .map_err(in_portuguese)?;
    close_the_old_password(&user, membership.firm_id).await
}

/// The person and an active membership, asked again here: they may have been suspended after the link was sent.
async fn owner_of_link(
    passwords: &Passwords<User>,
    new: &NewPassword<'_>,
) -> laravel::Result<Option<(User, FirmUser)>> {
    let Some(user) = passwords.validate(new.email, new.token).await? else {
        return Ok(None);
    };
    if user.deleted_at.is_some() {
        return Ok(None);
    }
    let membership = FirmUser::active_for_user(user.id).await?;
    Ok(membership.map(|membership| (user, membership)))
}

fn refused() -> laravel::Error {
    field_error("token", REFUSED)
}

fn in_portuguese(error: laravel::Error) -> laravel::Error {
    if error.status() == 422 { refused() } else { error }
}

async fn close_the_old_password(user: &User, firm_id: i64) -> laravel::Result<()> {
    let mail = PasswordChangedMail { name: &user.name };
    let notice = NewOutboxMail {
        firm_id,
        recipient_user_id: Some(user.id),
        recipient_email: user.email.clone(),
        subject: mail.subject(),
        text_body: mail.text_body()?,
        category: CATEGORY_PASSWORD_CHANGED.to_owned(),
        dedupe_key: None,
    };
    db::transaction(async |tx| {
        end_all_sessions(user.id).await?;
        clear_login_attempts_of_account(&user.email).await?;
        let action = "auth.password_reset";
        record_activity(None, Some(user.id), action, Some("User"), Some(user.id), json!({})).await?;
        mail_outbox::enqueue_in_tx(tx, notice).await
    })
    .await?;
    let _ = laravel::queue::dispatch(DeliverMailOutbox::default()).await;
    Ok(())
}
