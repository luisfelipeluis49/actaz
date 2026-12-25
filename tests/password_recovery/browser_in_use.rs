//! The link opens in a browser where somebody is, or was, signed in.

use app::services::security_hardening::ensure_policy_row;
use laravel::db;
use laravel::mail;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::{EMAIL, NEW_PASSWORD, ask, links, login, membership, recovery_app, token};

const ADMIN: &str = "admin@gammarogoncalves.com.br";
const REMEMBER_COOKIE: &str = "remember_web";

async fn link_token(app: &Application) -> String {
    let mail = mail::fake();
    ask(app, EMAIL).await.assert_redirect();
    let link = links(&mail, 1).await.remove(0);
    token(&link).to_owned()
}

async fn sign_in_admin(app: &Application) -> TestResponse {
    let device = app
        .post("/login")
        .json(json!({ "email": ADMIN, "password": "password", "remember": true }))
        .await;
    device.assert_redirect();
    device
}

/// Opens the page and sends the form, like a browser with the cookies of `device`.
async fn open_and_send(app: &Application, device: &TestResponse, token: &str) -> TestResponse {
    let page = app.get("/redefinir-senha").with_cookies_from(device).await;
    page.assert_ok()
        .assert_inertia()
        .component("Auth/ResetPassword")
        // Not even while somebody is signed in here does the page name them.
        .equals("auth.user", json!(null));
    let form = [
        ("email", EMAIL),
        ("token", token),
        ("password", NEW_PASSWORD),
        ("password_confirmation", NEW_PASSWORD),
    ];
    let done = app
        .post("/redefinir-senha")
        .with_cookies_from(device)
        .with_cookies_from(&page)
        .form(form)
        .await;
    done.assert_redirect_to("/login")
        .assert_session_has("status", "Senha alterada. Entre com a nova senha.");
    done
}

async fn firm_policy(assignment: &'static str) -> laravel::Result<()> {
    let firm_id = membership().await?.firm_id;
    ensure_policy_row(firm_id).await?;
    if assignment == "idle" {
        db::query!("UPDATE firm_security_policies SET idle_timeout_minutes = 30 WHERE firm_id = {firm_id}")
            .update()
            .await?;
    } else {
        db::query!("UPDATE firm_security_policies SET require_2fa_for_admins = true WHERE firm_id = {firm_id}")
            .update()
            .await?;
    }
    Ok(())
}

#[laravel::test(app = recovery_app)]
async fn an_expired_session_does_not_take_the_link_away(app: Application) -> laravel::Result<()> {
    firm_policy("idle").await?;
    let device = login(&app, "password").await;
    app.travel(31.minutes());
    let token = link_token(&app).await;

    let page = app.get("/redefinir-senha").with_cookies_from(&device).await;
    page.assert_ok().assert_inertia().equals("auth.user", json!(null));
    // The session ended all the same.
    app.get("/erp")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/login");
    open_and_send(&app, &page, &token).await;
    login(&app, NEW_PASSWORD).await.assert_redirect_to("/erp");
    Ok(())
}

/// The page was open before the limit, and the form is the first request after it.
#[laravel::test(app = recovery_app)]
async fn a_session_that_expires_while_the_password_is_typed_does_not_lose_it(app: Application) -> laravel::Result<()> {
    firm_policy("idle").await?;
    let device = login(&app, "password").await;
    app.travel(31.minutes());
    let token = link_token(&app).await;
    app.post("/redefinir-senha")
        .with_cookies_from(&device)
        .form([
            ("email", EMAIL),
            ("token", &token),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await
        .assert_redirect_to("/login")
        .assert_session_has("status", "Senha alterada. Entre com a nova senha.");
    login(&app, NEW_PASSWORD).await.assert_redirect_to("/erp");
    Ok(())
}

#[laravel::test(app = recovery_app)]
async fn an_administrator_who_must_set_up_the_second_factor_can_use_a_link(app: Application) -> laravel::Result<()> {
    firm_policy("second factor").await?;
    let device = sign_in_admin(&app).await;
    app.get("/erp")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/seguranca/2fa");
    let token = link_token(&app).await;
    open_and_send(&app, &device, &token).await;
    login(&app, NEW_PASSWORD).await.assert_redirect_to("/erp");
    Ok(())
}

/// Somebody else is signed in here with "remember me". Only this browser forgets them.
#[laravel::test(app = recovery_app)]
async fn the_browser_forgets_whoever_was_signed_in(app: Application) -> laravel::Result<()> {
    let elsewhere = sign_in_admin(&app).await;
    let here = sign_in_admin(&app).await;
    let token = link_token(&app).await;

    let done = open_and_send(&app, &here, &token).await;

    done.assert_cookie_expired(REMEMBER_COOKIE);
    let session_cookie = app.config().session.cookie.clone();
    for request in [
        // The session of before the reset, without its remember cookie.
        app.get("/erp").with_cookies_from(&here).cookie(REMEMBER_COOKIE, ""),
        app.get("/erp").with_cookies_from(&done),
    ] {
        request.await.assert_redirect_to("/login");
    }
    app.get("/erp").with_cookies_from(&elsewhere).await.assert_ok();
    app.get("/erp")
        .with_cookies_from(&elsewhere)
        .cookie(&session_cookie, "")
        .await
        .assert_ok();
    Ok(())
}
