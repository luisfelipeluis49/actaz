//! Password and second factor: the change signs out the other devices, not the one in use.

use app::models::UserTwoFactor;
use app::services::security_hardening::compute_totp_code;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use super::{
    assert_signed_in, assert_signed_out, default_sessions, only_remember_cookie, sign_in, stored_sessions, user,
};

/// The browser in use after `response`: its own cookies, then those of the answer.
async fn next_page(app: &Application, before: &TestResponse, response: &TestResponse) -> TestResponse {
    app.get("/seguranca/2fa")
        .with_cookies_from(before)
        .with_cookies_from(response)
        .await
}

#[laravel::test(app = default_sessions)]
async fn a_new_password_ends_the_other_devices_and_keeps_this_one(app: Application) -> laravel::Result<()> {
    let here = sign_in(&app, true).await;
    let other = sign_in(&app, true).await;

    let changed = app
        .post("/seguranca/senha")
        .with_cookies_from(&here)
        .form([("current_password", "password"), ("new_password", "Outra-Senha-2026")])
        .await;
    changed.assert_redirect_to("/seguranca/2fa");

    next_page(&app, &here, &changed).await.assert_ok();
    only_remember_cookie(&app, &changed, "/seguranca/2fa").await.assert_ok();
    assert_signed_out(&app, &other).await;
    only_remember_cookie(&app, &other, "/erp")
        .await
        .assert_redirect_to("/login");
    app.post("/login")
        .json(json!({ "email": super::EMAIL, "password": "password" }))
        .await
        .assert_status(422);
    Ok(())
}

async fn enable_two_factor(app: &Application, here: &TestResponse) -> laravel::Result<TestResponse> {
    app.post("/seguranca/2fa/iniciar")
        .with_cookies_from(here)
        .form([("current_password", "password")])
        .await
        .assert_redirect();
    let user_id = user().await?.id;
    let row = UserTwoFactor::query()
        .filter(UserTwoFactor::user_id.eq(user_id))
        .first_or_fail()
        .await?;
    let step = (laravel::now().timestamp().as_second() / 30) as u64;
    let code = compute_totp_code(row.totp_secret_encrypted.as_str(), step).expect("code");
    let confirmed = app
        .post("/seguranca/2fa/confirmar")
        .with_cookies_from(here)
        .form([("code", code)])
        .await;
    confirmed.assert_redirect_to("/seguranca/2fa");
    Ok(confirmed)
}

async fn assert_only_this_device_is_left(
    app: &Application,
    here: &TestResponse,
    answer: &TestResponse,
    other: &TestResponse,
) -> laravel::Result<()> {
    next_page(app, here, answer).await.assert_ok();
    assert_eq!(stored_sessions(user().await?.id).await?, 1);
    assert_signed_out(app, other).await;
    // Without the second factor, a remember cookie from before the change must not sign in.
    only_remember_cookie(app, other, "/erp")
        .await
        .assert_redirect_to("/login");
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn turning_the_second_factor_on_ends_the_other_devices(app: Application) -> laravel::Result<()> {
    let here = sign_in(&app, false).await;
    let other = sign_in(&app, true).await;
    let confirmed = enable_two_factor(&app, &here).await?;
    assert_only_this_device_is_left(&app, &here, &confirmed, &other).await
}

#[laravel::test(app = default_sessions)]
async fn turning_the_second_factor_off_ends_the_other_devices(app: Application) -> laravel::Result<()> {
    let here = sign_in(&app, false).await;
    enable_two_factor(&app, &here).await?;
    // Another device, signed in after 2FA was turned on.
    let user_id = user().await?.id;
    db::query!("UPDATE users SET remember_token = 'outro-aparelho' WHERE id = {user_id}")
        .update()
        .await?;
    let disabled = app
        .delete("/seguranca/2fa")
        .with_cookies_from(&here)
        .form([("current_password", "password")])
        .await;
    disabled.assert_redirect_to("/seguranca/2fa");
    next_page(&app, &here, &disabled).await.assert_ok();
    assert!(user().await?.remember_token.is_none());
    Ok(())
}

/// This device came in through its remember cookie, so its session hangs on the token that the change removes.
#[laravel::test(app = default_sessions)]
async fn a_remembered_device_stays_signed_in_when_it_changes_the_second_factor(
    app: Application,
) -> laravel::Result<()> {
    let login = sign_in(&app, true).await;
    let here = only_remember_cookie(&app, &login, "/erp").await;
    assert_signed_in(&app, &here).await;
    let confirmed = enable_two_factor(&app, &here).await?;
    next_page(&app, &here, &confirmed).await.assert_ok();
    assert_signed_out(&app, &login).await;
    Ok(())
}
