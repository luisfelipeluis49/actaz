//! The idle limit and the maximum session age of a firm also end "remember me" (#476, ADR 0062).
//!
//! `travel` moves the clock of the application, of the session rows and of the browser's cookies. After more than
//! `SESSION_LIFETIME` (120 minutes) the row and the session cookie are gone, and only the remember cookie is left.

use app::models::FirmUser;
use app::services::security_hardening::ensure_policy_row;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::{
    EMAIL, SLOW_PORTAL_PAGE, assert_signed_in, assert_signed_out, default_sessions, join_another_firm,
    only_remember_cookie, sign_in, stored_sessions, user,
};

const REMEMBER_COOKIE: &str = "remember_web";
const REFUSED: &str = "Seu escritório limita o tempo da sessão. Entre novamente com a sua senha.";

async fn limit(firm_id: i64, idle_minutes: Option<i32>, age_hours: Option<i32>) -> laravel::Result<()> {
    ensure_policy_row(firm_id).await?;
    db::query!(
        "UPDATE firm_security_policies SET idle_timeout_minutes = {idle_minutes}, max_session_age_hours = {age_hours}
         WHERE firm_id = {firm_id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn first_firm() -> laravel::Result<i64> {
    let member = FirmUser::active_for_user(user().await?.id).await?;
    Ok(member.expect("active membership").firm_id)
}

async fn limit_first_firm(idle_minutes: Option<i32>, age_hours: Option<i32>) -> laravel::Result<()> {
    limit(first_firm().await?, idle_minutes, age_hours).await
}

/// The next page of a browser that holds the cookies of `login` asks for the password, and so does the one after it.
async fn assert_must_type_the_password(app: &Application, login: &TestResponse, message: &str) {
    let refused = app.get("/erp").with_cookies_from(login).await;
    refused.assert_redirect_to("/login");

    let form = app
        .get("/login")
        .with_cookies_from(login)
        .with_cookies_from(&refused)
        .await;
    form.assert_ok()
        .assert_inertia()
        .component("Auth/Login")
        .equals("status", message)
        .equals("auth.user", json!(null));

    app.get("/erp")
        .with_cookies_from(login)
        .with_cookies_from(&refused)
        .with_cookies_from(&form)
        .await
        .assert_redirect_to("/login");
}

#[laravel::test(app = default_sessions)]
async fn after_the_idle_limit_remember_me_asks_for_the_password(app: Application) -> laravel::Result<()> {
    limit_first_firm(Some(30), None).await?;
    let login = sign_in(&app, true).await;
    app.travel(29.minutes());
    assert_signed_in(&app, &login).await;

    app.travel(31.minutes());
    assert_must_type_the_password(&app, &login, "Sua sessão expirou por inatividade.").await;
    assert_signed_out(&app, &login).await;
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn after_the_maximum_age_remember_me_asks_for_the_password(app: Application) -> laravel::Result<()> {
    limit_first_firm(None, Some(1)).await?;
    let login = sign_in(&app, true).await;
    app.travel(40.minutes());
    assert_signed_in(&app, &login).await;

    app.travel(40.minutes());
    assert_must_type_the_password(&app, &login, "Sua sessão atingiu o tempo máximo permitido.").await;
    assert_signed_out(&app, &login).await;
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn an_expired_session_answers_a_json_request_with_401(app: Application) -> laravel::Result<()> {
    limit_first_firm(Some(30), None).await?;
    let login = sign_in(&app, true).await;
    app.travel(31.minutes());
    app.get("/erp")
        .with_cookies_from(&login)
        .header("accept", "application/json")
        .await
        .assert_status(401);
    assert_signed_out(&app, &login).await;
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn without_a_limit_remember_me_signs_in_again(app: Application) -> laravel::Result<()> {
    limit_first_firm(None, None).await?;
    let login = sign_in(&app, true).await;
    app.travel(1.day());

    let back = app.get("/erp").with_cookies_from(&login).await;
    back.assert_ok().assert_cookie_missing(REMEMBER_COOKIE);
    assert_signed_in(&app, &back).await;
    Ok(())
}

/// The row of the session is gone, so nothing says how long the person was away.
#[laravel::test(app = default_sessions)]
async fn a_browser_that_was_closed_for_a_day_asks_for_the_password(app: Application) -> laravel::Result<()> {
    limit_first_firm(None, Some(720)).await?;
    let login = sign_in(&app, true).await;
    db::query!("DELETE FROM sessions").delete().await?;
    app.travel(1.day());

    assert_must_type_the_password(&app, &login, REFUSED).await;
    assert_signed_out(&app, &login).await;
    app.get("/erp")
        .with_cookies_from(&login)
        .await
        .assert_cookie_expired(REMEMBER_COOKIE);
    assert_eq!(stored_sessions(user().await?.id).await?, 0);
    Ok(())
}

/// The page was left open too long, and the form in it goes to a server that no longer knows the session.
#[laravel::test(app = default_sessions)]
async fn a_form_sent_after_the_session_ended_says_why_the_password_is_needed(app: Application) -> laravel::Result<()> {
    limit_first_firm(Some(30), None).await?;
    let login = sign_in(&app, true).await;
    db::query!("DELETE FROM sessions").delete().await?;

    let refused = app
        .post("/seguranca/senha")
        .with_cookies_from(&login)
        .form([("current_password", "password"), ("new_password", "Outra-Senha-2026")])
        .await;
    refused.assert_redirect_to("/login");
    app.get("/login")
        .with_cookies_from(&refused)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("status", REFUSED);
    Ok(())
}

/// The public website shows the same `status`, so the message must not wait for the next page.
#[laravel::test(app = default_sessions)]
async fn the_login_page_says_why_only_once(app: Application) -> laravel::Result<()> {
    limit_first_firm(Some(30), None).await?;
    let login = sign_in(&app, true).await;
    let form = only_remember_cookie(&app, &login, "/login").await;
    form.assert_ok().assert_inertia().equals("status", REFUSED);

    app.get("/")
        .with_cookies_from(&form)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("status", json!(null));
    Ok(())
}

/// The answers that leave before the staff checks, and the pages without them, must not sign in either.
#[laravel::test(app = default_sessions)]
async fn no_page_signs_in_with_the_remember_cookie_under_a_limit(app: Application) -> laravel::Result<()> {
    limit_first_firm(Some(30), None).await?;
    let login = sign_in(&app, true).await;
    db::query!("DELETE FROM sessions").delete().await?;

    let reload = app
        .get("/erp")
        .with_cookies_from(&login)
        .header("x-inertia", "true")
        .header("x-inertia-version", "versao-antiga")
        .await;
    reload.assert_status(409);
    only_remember_cookie(&app, &login, SLOW_PORTAL_PAGE)
        .await
        .assert_redirect_to("/login");
    let portal = only_remember_cookie(&app, &login, "/portal/entrar").await;
    portal.assert_ok().assert_inertia().equals("auth.user", json!(null));
    let website = only_remember_cookie(&app, &login, "/").await;
    website
        .assert_ok()
        .assert_inertia()
        .equals("auth.user", json!(null))
        .equals("status", json!(null));

    assert_eq!(stored_sessions(user().await?.id).await?, 0);
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn another_device_within_its_limit_stays_signed_in(app: Application) -> laravel::Result<()> {
    limit_first_firm(Some(30), Some(1)).await?;
    let office = sign_in(&app, true).await;
    app.travel(20.minutes());
    let home = sign_in(&app, true).await;
    app.travel(20.minutes());

    assert_signed_out(&app, &office).await;
    assert_signed_in(&app, &home).await;
    only_remember_cookie(&app, &office, "/erp")
        .await
        .assert_redirect_to("/login");
    assert_signed_in(&app, &home).await;
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn the_limit_of_any_active_firm_counts_for_remember_me(app: Application) -> laravel::Result<()> {
    limit_first_firm(None, None).await?;
    let other = join_another_firm(user().await?.id).await?;
    limit(other.firm_id, Some(30), None).await?;
    let login = sign_in(&app, true).await;
    app.travel(1.day());
    assert_must_type_the_password(&app, &login, REFUSED).await;

    db::query!("UPDATE firm_user SET active = false, status = 'suspenso', suspended_at = now() WHERE id = {other.id}")
        .update()
        .await?;
    only_remember_cookie(&app, &login, "/erp").await.assert_ok();
    Ok(())
}

/// The new limit counts from what the open session knows; it does not end a session that is in use.
#[laravel::test(app = default_sessions)]
async fn a_limit_that_the_firm_sets_later_applies_to_open_sessions(app: Application) -> laravel::Result<()> {
    limit_first_firm(None, None).await?;
    let login = sign_in(&app, true).await;
    let remembered = only_remember_cookie(&app, &login, "/erp").await;
    remembered.assert_ok();

    limit_first_firm(Some(30), None).await?;
    app.travel(20.minutes());
    assert_signed_in(&app, &login).await;
    assert_signed_in(&app, &remembered).await;

    app.travel(31.minutes());
    assert_signed_out(&app, &login).await;
    assert_signed_out(&app, &remembered).await;
    only_remember_cookie(&app, &login, "/erp")
        .await
        .assert_redirect_to("/login");
    Ok(())
}

/// Two people share a browser: the refused cookie of the first must not take the new one of the second with it.
#[laravel::test(app = default_sessions)]
async fn the_refusal_leaves_the_new_cookie_of_the_next_person_alone(app: Application) -> laravel::Result<()> {
    limit_first_firm(None, None).await?;
    let limited = join_another_firm(user().await?.id).await?;
    limit(limited.firm_id, Some(30), None).await?;
    let first = sign_in(&app, true).await;
    app.travel(1.day());

    let second = app
        .post("/login")
        .with_cookies_from(&first)
        .json(json!({ "email": "colaborador@gammarogoncalves.com.br", "password": "password", "remember": true }))
        .await;
    second.assert_redirect_to("/erp");
    app.travel(1.day());

    let back = app
        .get("/erp")
        .with_cookies_from(&first)
        .with_cookies_from(&second)
        .await;
    back.assert_ok()
        .assert_inertia()
        .equals("auth.user.email", "colaborador@gammarogoncalves.com.br");
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn the_password_opens_a_new_session_after_the_refusal(app: Application) -> laravel::Result<()> {
    limit_first_firm(Some(5), Some(1)).await?;
    let old = sign_in(&app, true).await;
    app.travel(1.day());
    let refused = app.get("/erp").with_cookies_from(&old).await;
    refused.assert_redirect_to("/login");

    let again = app
        .post("/login")
        .with_cookies_from(&old)
        .with_cookies_from(&refused)
        .json(json!({ "email": EMAIL, "password": "password", "remember": true }))
        .await;
    again.assert_redirect_to("/erp");
    assert_signed_in(&app, &again).await;
    Ok(())
}
