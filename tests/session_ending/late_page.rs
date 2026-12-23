//! A page that started before a logout and answers after it. The order is fixed: the page reads its session and its
//! user, then the logout runs from start to end, then the page writes its session and answers.

use std::future::IntoFuture;
use std::sync::Arc;
use std::time::Duration;

use laravel::testing::prelude::*;
use laravel::testing::{TestRequest, TestResponse};

use super::{
    PAUSES, Pause, SLOW_PAGE, SLOW_PORTAL_PAGE, app_with_driver, assert_signed_in, assert_signed_out, default_sessions,
    session_cookie, sign_in, stored_sessions, user,
};

/// Runs the slow page around a whole logout and returns the page's late answer.
async fn page_around_logout(app: &Application, login: &TestResponse, name: &str, page: TestRequest) -> TestResponse {
    let pause = Arc::new(Pause::default());
    PAUSES
        .lock()
        .expect("not poisoned")
        .insert(name.to_owned(), Arc::clone(&pause));
    let page = page.header("x-pausa", name);
    let logout = async {
        pause.started.notified().await;
        app.post("/logout")
            .with_cookies_from(login)
            .await
            .assert_redirect_to("/login");
        pause.go.notify_one();
    };
    // Without the limit, a page that never reaches its handler would hang the test instead of failing it.
    let both = async { tokio::join!(page.into_future(), logout) };
    let (answer, ()) = tokio::time::timeout(Duration::from_secs(60), both)
        .await
        .expect("the slow page and the logout finish");
    answer.assert_ok();
    answer
}

#[laravel::test(app = default_sessions)]
async fn a_late_page_does_not_bring_the_session_back(app: Application) -> laravel::Result<()> {
    let login = sign_in(&app, false).await;
    let page = app.get(SLOW_PAGE).with_cookies_from(&login);
    let late = page_around_logout(&app, &login, "session", page).await;

    assert_eq!(stored_sessions(user().await?.id).await?, 0);
    assert_signed_out(&app, &login).await;
    assert_signed_out(&app, &late).await;
    Ok(())
}

fn cookie_sessions() -> Application {
    app_with_driver("cookie")
}

/// The control: the same order of events with the driver that `session_driver_check` refuses in production.
#[laravel::test(app = cookie_sessions)]
async fn with_the_cookie_driver_a_late_page_does_bring_the_session_back(app: Application) {
    let login = sign_in(&app, false).await;
    let page = app.get(SLOW_PAGE).with_cookies_from(&login);
    let late = page_around_logout(&app, &login, "cookie", page).await;

    assert_signed_in(&app, &login).await;
    assert_signed_in(&app, &late).await;
}

/// The late page signs in with the remember cookie, so it writes a new session, which no logout has seen.
async fn assert_late_remembered_page_stays_signed_out(app: &Application, path: &str) {
    let login = sign_in(app, true).await;
    let page = app.get(path).with_cookies_from(&login).cookie(&session_cookie(app), "");
    let late = page_around_logout(app, &login, path, page).await;

    assert_signed_out(app, &login).await;
    assert_signed_out(app, &late).await;
}

#[laravel::test(app = default_sessions)]
async fn a_late_page_with_the_remember_cookie_does_not_sign_in_again(app: Application) {
    assert_late_remembered_page_stays_signed_out(&app, SLOW_PAGE).await;
}

/// Portal pages also load a member who is signed in, to share them with the page.
#[laravel::test(app = default_sessions)]
async fn a_late_portal_page_with_the_remember_cookie_does_not_sign_in_again(app: Application) {
    assert_late_remembered_page_stays_signed_out(&app, SLOW_PORTAL_PAGE).await;
}

/// Two answers leave before the staff checks run, but after the shared props loaded the user and opened a session.
async fn assert_page_cut_short_stays_signed_out(
    app: &Application,
    headers: &[(&str, &str)],
    status: u16,
) -> laravel::Result<()> {
    let login = sign_in(app, true).await;
    let mut page = app
        .get("/erp")
        .with_cookies_from(&login)
        .cookie(&session_cookie(app), "");
    for (name, value) in headers {
        page = page.header(*name, *value);
    }
    let page = page.await;
    page.assert_status(status);
    assert_eq!(stored_sessions(user().await?.id).await?, 2);

    app.post("/logout").with_cookies_from(&login).await.assert_redirect();

    assert_signed_out(app, &page).await;
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn a_version_reload_with_the_remember_cookie_does_not_outlive_a_logout(app: Application) -> laravel::Result<()> {
    let old_page = [("x-inertia", "true"), ("x-inertia-version", "versao-antiga")];
    assert_page_cut_short_stays_signed_out(&app, &old_page, 409).await
}

#[laravel::test(app = default_sessions)]
async fn a_refused_api_token_with_the_remember_cookie_does_not_outlive_a_logout(
    app: Application,
) -> laravel::Result<()> {
    let api_token = [("authorization", "Bearer actaz_pat_x")];
    assert_page_cut_short_stays_signed_out(&app, &api_token, 403).await
}
