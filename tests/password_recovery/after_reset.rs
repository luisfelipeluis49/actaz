//! What a reset ends, and what it must leave as it was.

use app::mail::OutboxPlainMail;
use app::services::security_hardening::{check_login_locked, ensure_policy_row, record_failed_login};
use laravel::db;
use laravel::mail;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use super::{EMAIL, NEW_PASSWORD, ask, links, login, membership, recovery_app, set_password, token, user};

/// Asks for a link and sets [`NEW_PASSWORD`] with it.
async fn recover(app: &Application) -> TestResponse {
    let mail = mail::fake();
    ask(app, EMAIL).await.assert_redirect();
    let link = links(&mail, 1).await.remove(0);
    let done = set_password(app, EMAIL, token(&link), NEW_PASSWORD).await;
    done.assert_redirect_to("/login");
    let notices = mail.sent::<OutboxPlainMail>();
    let notice = notices.last().expect("a notice").mailable();
    assert_eq!(notice.subject, "Sua senha foi alterada — ActaZ");
    assert!(!notice.body.contains("http"), "no link to imitate: {}", notice.body);
    done
}

#[laravel::test(app = recovery_app)]
async fn a_reset_ends_every_session_and_remember_cookie(app: Application) -> laravel::Result<()> {
    let device = login(&app, "password").await;
    device.assert_redirect_to("/erp");
    app.get("/erp").with_cookies_from(&device).await.assert_ok();

    let done = recover(&app).await;

    let user = user().await?;
    let sessions = db::query!("SELECT count(*) FROM sessions WHERE user_id = {user.id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(sessions, Some(0), "nobody is signed in by a reset");
    assert!(user.remember_token.is_none());
    let session_cookie = app.config().session.cookie.clone();
    for request in [
        app.get("/erp").with_cookies_from(&device),
        app.get("/erp").with_cookies_from(&device).cookie(&session_cookie, ""),
        app.get("/erp").with_cookies_from(&done),
    ] {
        request.await.assert_redirect_to("/login");
    }
    app.assert_database_has(
        "activity_log",
        json!({ "action": "auth.password_reset", "user_id": user.id }),
    )
    .await;
    Ok(())
}

async fn turn_on_two_factor() -> laravel::Result<()> {
    let user_id = user().await?.id;
    let secret = laravel::crypt::encrypt_string("JBSWY3DPEHPK3PXP")?;
    let codes = laravel::crypt::encrypt_string("[]")?;
    db::query!(
        "INSERT INTO user_two_factor
            (user_id, totp_secret_encrypted, recovery_codes_hashes_encrypted, enabled_at, failed_attempts)
         VALUES ({user_id}, {secret}, {codes}, now(), 0)"
    )
    .statement()
    .await?;
    Ok(())
}

/// The link proves the mailbox, not the phone.
#[laravel::test(app = recovery_app)]
async fn the_second_factor_is_still_asked_after_a_reset(app: Application) -> laravel::Result<()> {
    turn_on_two_factor().await?;
    recover(&app).await;
    let waiting = login(&app, NEW_PASSWORD).await;
    waiting.assert_redirect_to("/login/2fa");
    app.get("/erp")
        .with_cookies_from(&waiting)
        .await
        .assert_redirect_to("/login");
    Ok(())
}

#[laravel::test(app = recovery_app)]
async fn a_login_that_waits_for_its_code_ends_with_the_reset(app: Application) -> laravel::Result<()> {
    turn_on_two_factor().await?;
    let thief = login(&app, "password").await;
    thief.assert_redirect_to("/login/2fa");
    recover(&app).await;
    app.post("/login/2fa")
        .with_cookies_from(&thief)
        .form([("code", "000000")])
        .await
        .assert_redirect_to("/login")
        .assert_session_has("status", "A senha desta conta foi alterada. Entre novamente.");
    Ok(())
}

/// The person was locked out on one device and opens the link on another.
#[laravel::test(app = recovery_app)]
async fn a_reset_clears_the_failed_logins_from_every_address(app: Application) -> laravel::Result<()> {
    for _ in 0..5 {
        record_failed_login(EMAIL, "203.0.113.9").await?;
        record_failed_login("admin@gammarogoncalves.com.br", "203.0.113.9").await?;
    }
    assert!(check_login_locked(EMAIL, "203.0.113.9").await?.is_some());
    recover(&app).await;
    assert!(check_login_locked(EMAIL, "203.0.113.9").await?.is_none());
    let other = check_login_locked("admin@gammarogoncalves.com.br", "203.0.113.9").await?;
    assert!(other.is_some(), "the lock of another account stays");
    Ok(())
}

#[laravel::test(app = recovery_app)]
async fn the_new_password_follows_the_rules_of_the_firm(app: Application) -> laravel::Result<()> {
    let firm_id = membership().await?.firm_id;
    ensure_policy_row(firm_id).await?;
    db::query!("UPDATE firm_security_policies SET min_password_length = 14 WHERE firm_id = {firm_id}")
        .update()
        .await?;
    let mail = mail::fake();
    ask(&app, EMAIL).await.assert_redirect();
    let link = links(&mail, 1).await.remove(0);
    set_password(&app, EMAIL, token(&link), "Curta-2026")
        .await
        .assert_invalid_messages(&[("password", "A senha deve ter pelo menos 14 caracteres.")]);
    // The refusal does not use up the link.
    set_password(&app, EMAIL, token(&link), NEW_PASSWORD)
        .await
        .assert_redirect_to("/login");
    Ok(())
}
