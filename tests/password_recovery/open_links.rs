//! What ends a link that was sent and not used yet.

use laravel::cache;
use laravel::db;
use laravel::mail;
use laravel::testing::prelude::*;

use super::{EMAIL, NEW_PASSWORD, ask, links, login, recovery_app, set_password, token, user};

const OWN_CHOICE: &str = "Escolhida-Pela-Dona-1";

/// A thief who reads the mailbox has a link; its owner notices something.
async fn open_link(app: &Application) -> String {
    let mail = mail::fake();
    ask(app, EMAIL).await.assert_redirect();
    let link = links(&mail, 1).await.remove(0);
    token(&link).to_owned()
}

/// The entry that `security_hardening::end_reset_link` deletes. laravel-rust does not promise this name: if this test
/// fails after an update, look for the new one in `laravel::auth::Passwords`.
async fn broker_entry_exists() -> laravel::Result<bool> {
    cache::has(&format!("password_reset:web:{}", user().await?.id)).await
}

async fn assert_worthless(app: &Application, token: &str) -> laravel::Result<()> {
    assert!(!broker_entry_exists().await?);
    let before = user().await?.password;
    set_password(app, EMAIL, token, NEW_PASSWORD)
        .await
        .assert_invalid(&["token"]);
    assert_eq!(user().await?.password.as_str(), before.as_str());
    Ok(())
}

#[laravel::test(app = recovery_app)]
async fn a_new_password_on_the_security_page_ends_the_link(app: Application) -> laravel::Result<()> {
    let here = login(&app, "password").await;
    let token = open_link(&app).await;
    assert!(broker_entry_exists().await?, "the name of the entry changed");

    app.post("/seguranca/senha")
        .with_cookies_from(&here)
        .form([("current_password", "password"), ("new_password", OWN_CHOICE)])
        .await
        .assert_redirect_to("/seguranca/2fa");

    assert_worthless(&app, &token).await?;
    login(&app, OWN_CHOICE).await.assert_redirect_to("/erp");
    Ok(())
}

#[laravel::test(app = recovery_app)]
async fn signing_out_everywhere_ends_the_link(app: Application) -> laravel::Result<()> {
    let here = login(&app, "password").await;
    let token = open_link(&app).await;
    app.post("/seguranca/sair-de-todos")
        .with_cookies_from(&here)
        .await
        .assert_redirect_to("/login");
    assert_worthless(&app, &token).await
}

/// Taken back within the hour, a suspension must not bring the old link to life.
#[laravel::test(app = recovery_app)]
async fn a_suspension_ends_the_link_for_good(app: Application) -> laravel::Result<()> {
    let token = open_link(&app).await;
    let member = super::membership().await?;
    app::services::user_lifecycle::revoke_member_access(member.firm_id, member.user_id).await?;
    // Another active firm keeps the sessions and the link, so here nothing has ended yet.
    assert!(broker_entry_exists().await?);

    super::set_status(&member, "suspenso").await?;
    app::services::user_lifecycle::revoke_member_access(member.firm_id, member.user_id).await?;
    super::set_status(&member, "ativo").await?;
    assert_worthless(&app, &token).await
}

#[laravel::test(app = recovery_app)]
async fn a_deleted_account_gets_no_link_and_cannot_use_one(app: Application) -> laravel::Result<()> {
    let token = open_link(&app).await;
    let before = user().await?.password;
    db::query!("UPDATE users SET deleted_at = now() WHERE email = {EMAIL}")
        .update()
        .await?;
    set_password(&app, EMAIL, &token, NEW_PASSWORD)
        .await
        .assert_invalid(&["token"]);
    assert_eq!(user().await?.password.as_str(), before.as_str());

    let mail = mail::fake();
    app.travel(laravel::time::ToSpan::seconds(91));
    ask(&app, EMAIL).await.assert_redirect_to("/esqueci-senha");
    links(&mail, 0).await;
    Ok(())
}
