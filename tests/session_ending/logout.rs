use laravel::testing::prelude::*;

use super::{
    assert_signed_in, assert_signed_out, default_sessions, only_remember_cookie, sign_in, stored_sessions, user,
};

#[laravel::test(app = default_sessions)]
async fn the_old_cookie_is_useless_after_a_logout(app: Application) -> laravel::Result<()> {
    let login = sign_in(&app, false).await;
    assert_signed_in(&app, &login).await;
    assert_eq!(stored_sessions(user().await?.id).await?, 1);

    app.post("/logout")
        .with_cookies_from(&login)
        .await
        .assert_redirect_to("/login");

    assert_signed_out(&app, &login).await;
    assert_eq!(stored_sessions(user().await?.id).await?, 0);
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn a_logout_leaves_the_other_device_signed_in(app: Application) {
    let office = sign_in(&app, false).await;
    let home = sign_in(&app, false).await;
    app.post("/logout").with_cookies_from(&office).await.assert_redirect();
    assert_signed_out(&app, &office).await;
    assert_signed_in(&app, &home).await;
}

#[laravel::test(app = default_sessions)]
async fn the_remember_cookie_is_useless_after_a_logout(app: Application) {
    let login = sign_in(&app, true).await;
    only_remember_cookie(&app, &login, "/erp").await.assert_ok();

    app.post("/logout").with_cookies_from(&login).await.assert_redirect();

    only_remember_cookie(&app, &login, "/erp")
        .await
        .assert_redirect_to("/login");
}

/// Pages that load at the same time with only the remember cookie each get a session of their own.
#[laravel::test(app = default_sessions)]
async fn a_logout_ends_every_session_that_the_remember_cookie_opened(app: Application) {
    let login = sign_in(&app, true).await;
    let first = only_remember_cookie(&app, &login, "/erp").await;
    let second = only_remember_cookie(&app, &login, "/erp").await;
    assert_signed_in(&app, &first).await;

    app.post("/logout").with_cookies_from(&second).await.assert_redirect();

    assert_signed_out(&app, &first).await;
    assert_signed_out(&app, &second).await;
}
