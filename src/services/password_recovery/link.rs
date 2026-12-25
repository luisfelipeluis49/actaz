//! The request for a link, and the e-mail that carries it.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::auth::Passwords;
use laravel::rate_limit::{self, Limit};
use laravel::time::ToSpan;
use serde_json::json;

use super::LINK_MINUTES;
use crate::mail::PasswordResetLinkMail;
use crate::models::{Firm, FirmUser, User, record_activity};
use crate::services::mail_outbox::{CATEGORY_PASSWORD_RESET, NewOutboxMail, enqueue_and_dispatch};
use crate::services::security_hardening::email_hash;

/// The broker sends nothing for 60 seconds after a link. This pause is longer, so every request that gets through here
/// also ends the older link.
const PAUSE_SECONDS: i64 = 90;
const LINKS_PER_HOUR: u32 = 5;

/// Whether one more link may go to this address. It counts the typed address and does not look for an account, so the
/// limit tells nobody who has one.
pub async fn may_ask(email: &str) -> laravel::Result<bool> {
    let address = email_hash(email);
    let pause = Limit::per(1, PAUSE_SECONDS.seconds());
    if rate_limit::attempt(&format!("password-recovery:pause:{address}"), pause)
        .await?
        .is_err()
    {
        return Ok(false);
    }
    let hour = Limit::per_hour(LINKS_PER_HOUR);
    Ok(rate_limit::attempt(&format!("password-recovery:hour:{address}"), hour)
        .await?
        .is_ok())
}

/// Sends a link to the account behind `email`, if it is an active member of a firm.
///
/// Suspended, removed and invited people get none (ADR 0062). Nobody is told: the page gives the same answer to all.
/// Run it after the answer, because it takes longer for an account that exists.
pub async fn send_link(
    passwords: &Passwords<User>,
    email: &str,
    host_firm_id: Option<i64>,
    address_of: impl Fn(&Firm) -> String + Send,
) -> laravel::Result<()> {
    let Some(user) = User::query().filter(User::email.eq(email)).first().await? else {
        return Ok(());
    };
    let Some(firm) = firm_of(&user, host_firm_id).await? else {
        return Ok(());
    };
    let origin = address_of(&firm);
    passwords
        .send_reset_link_with(email, async |user: User, token: String| {
            queue_link(&firm, &user, &reset_url(&origin, &token, email)).await
        })
        .await
}

/// The firm in whose name the link goes out: the one whose address was open, if the person works there, else their
/// first active one.
async fn firm_of(user: &User, host_firm_id: Option<i64>) -> laravel::Result<Option<Firm>> {
    if user.deleted_at.is_some() {
        return Ok(None);
    }
    let here = match host_firm_id {
        Some(firm_id) => FirmUser::active_in_firm(user.id, firm_id).await?,
        None => None,
    };
    let membership = match here {
        Some(membership) => Some(membership),
        None => FirmUser::active_for_user(user.id).await?,
    };
    match membership {
        Some(membership) => Ok(Some(Firm::find_or_fail(membership.firm_id).await?)),
        None => Ok(None),
    }
}

/// Token and address stand behind the `#`. A browser never sends that part, so neither the server, nor a proxy, nor the
/// log, nor another site gets it.
fn reset_url(origin: &str, token: &str, email: &str) -> String {
    let address = URL_SAFE_NO_PAD.encode(email);
    format!("{}/redefinir-senha#{token}.{address}", origin.trim_end_matches('/'))
}

async fn queue_link(firm: &Firm, user: &User, url: &str) -> laravel::Result<()> {
    let mail = PasswordResetLinkMail {
        name: &user.name,
        url,
        minutes: LINK_MINUTES,
    };
    enqueue_and_dispatch(NewOutboxMail {
        firm_id: firm.id,
        recipient_user_id: Some(user.id),
        recipient_email: user.email.clone(),
        subject: mail.subject(),
        text_body: mail.text_body(),
        category: CATEGORY_PASSWORD_RESET.to_owned(),
        dedupe_key: None,
    })
    .await?;
    let action = "auth.password_reset_requested";
    record_activity(None, Some(user.id), action, Some("User"), Some(user.id), json!({})).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::reset_url;

    #[test]
    fn the_secret_part_of_the_link_is_never_sent_to_a_server() {
        let url = reset_url("https://escritorio.test/", "tok_en-1", "ana@escritorio.test");
        let (sent, kept) = url.split_once('#').expect("a fragment");
        assert_eq!(sent, "https://escritorio.test/redefinir-senha");
        assert_eq!(kept, "tok_en-1.YW5hQGVzY3JpdG9yaW8udGVzdA");
    }
}
