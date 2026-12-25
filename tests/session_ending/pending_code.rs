//! A login that waits for the code of the second factor has no user yet, so ending the user's sessions does not reach
//! it (#476).

use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::security_settings::{current_code, enable_two_factor, password_step};
use super::{assert_signed_in, assert_signed_out, default_sessions, session_cookie, sign_in, stored_sessions, user};

async fn send_code(app: &Application, waiting: &TestResponse) -> laravel::Result<TestResponse> {
    Ok(app
        .post("/login/2fa")
        .with_cookies_from(waiting)
        .form([("code", current_code().await?)])
        .await)
}

async fn last_used_step() -> laravel::Result<Option<i64>> {
    let user_id = user().await?.id;
    let step = db::query!("SELECT last_used_step FROM user_two_factor WHERE user_id = {user_id}")
        .scalar::<Option<i64>>()
        .await?;
    Ok(step.flatten())
}

#[laravel::test(app = default_sessions)]
async fn a_new_password_ends_a_login_that_waits_for_the_code(app: Application) -> laravel::Result<()> {
    let here = sign_in(&app, false).await;
    let here = enable_two_factor(&app, &here).await?;
    let waiting = password_step(&app).await?;

    app.post("/seguranca/senha")
        .with_cookies_from(&here)
        .form([("current_password", "password"), ("new_password", "Outra-Senha-2026")])
        .await
        .assert_redirect_to("/seguranca/2fa");
    let refused = send_code(&app, &waiting).await?;

    refused.assert_redirect_to("/login");
    assert_eq!(
        last_used_step().await?,
        None,
        "the refused login leaves the code unused"
    );
    app.get("/login")
        .with_cookies_from(&refused)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("status", "A senha desta conta foi alterada. Entre novamente.");
    assert_signed_out(&app, &refused).await;
    // The waiting login is over: a second try does not get to the code either.
    send_code(&app, &waiting).await?.assert_redirect_to("/login");
    assert_eq!(
        stored_sessions(user().await?.id).await?,
        1,
        "only the device that changed the password"
    );
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn a_code_that_comes_too_late_says_so_on_the_login_page(app: Application) -> laravel::Result<()> {
    let here = sign_in(&app, false).await;
    enable_two_factor(&app, &here).await?;
    let waiting = password_step(&app).await?;
    app.travel(11.minutes());

    let late = send_code(&app, &waiting).await?;
    late.assert_redirect_to("/login");
    app.get("/login")
        .with_cookies_from(&late)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("status", "O tempo para digitar o código acabou. Entre novamente.");
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn the_password_step_gives_the_session_a_new_id(app: Application) -> laravel::Result<()> {
    let here = sign_in(&app, false).await;
    enable_two_factor(&app, &here).await?;
    db::query!("UPDATE user_two_factor SET last_used_step = NULL")
        .update()
        .await?;

    let form = app.get("/login").await;
    let waiting = app
        .post("/login")
        .with_cookies_from(&form)
        .json(json!({ "email": super::EMAIL, "password": "password" }))
        .await;
    waiting.assert_redirect_to("/login/2fa");
    let name = session_cookie(&app);
    assert_ne!(waiting.cookie(&name), form.cookie(&name));

    // The id from before the password knows nothing of the waiting login.
    send_code(&app, &form).await?.assert_redirect_to("/login");
    let signed_in = send_code(&app, &waiting).await?;
    signed_in.assert_redirect_to("/erp");
    assert_signed_in(&app, &signed_in).await;
    Ok(())
}
