//! How long a link lives, and what a wrong one gets.

use laravel::mail;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::{EMAIL, NEW_PASSWORD, ask, links, login, recovery_app, set_password, token};

const REFUSED: &str = "Este link não vale mais. Peça um novo link para redefinir a senha.";

async fn assert_refused(app: &Application, email: &str, token: &str) {
    set_password(app, email, token, NEW_PASSWORD)
        .await
        .assert_invalid_messages(&[("token", REFUSED)]);
}

#[laravel::test(app = recovery_app)]
async fn a_link_works_once(app: Application) {
    let mail = mail::fake();
    ask(&app, EMAIL).await.assert_redirect();
    let link = links(&mail, 1).await.remove(0);
    set_password(&app, EMAIL, token(&link), NEW_PASSWORD)
        .await
        .assert_redirect_to("/login");
    set_password(&app, EMAIL, token(&link), "Senha-Do-Ladrao-1")
        .await
        .assert_invalid_messages(&[("token", REFUSED)]);
    login(&app, "password").await.assert_status(422);
    login(&app, NEW_PASSWORD).await.assert_redirect_to("/erp");
}

/// Both requests pass the check of the token before either of them uses it up.
#[laravel::test(app = recovery_app)]
async fn of_two_requests_at_the_same_time_one_sets_the_password(app: Application) {
    let mail = mail::fake();
    ask(&app, EMAIL).await.assert_redirect();
    let link = links(&mail, 1).await.remove(0);
    let (one, two) = tokio::join!(
        set_password(&app, EMAIL, token(&link), "Senha-Numero-Um-1"),
        set_password(&app, EMAIL, token(&link), "Senha-Numero-Dois-2"),
    );
    let accepted = [&one, &two].map(|answer| answer.header("location").is_some_and(|to| to.ends_with("/login")));
    assert_ne!(accepted[0], accepted[1], "exactly one is accepted: {accepted:?}");
    let refused = if accepted[0] { &two } else { &one };
    refused.assert_invalid(&["token"]);
}

#[laravel::test(app = recovery_app)]
async fn a_link_ends_after_an_hour(app: Application) {
    let mail = mail::fake();
    ask(&app, EMAIL).await.assert_redirect();
    let link = links(&mail, 1).await.remove(0);
    app.travel(61.minutes());
    assert_refused(&app, EMAIL, token(&link)).await;
}

#[laravel::test(app = recovery_app)]
async fn a_new_request_ends_the_older_link(app: Application) {
    let mail = mail::fake();
    ask(&app, EMAIL).await.assert_redirect();
    links(&mail, 1).await;
    app.travel(91.seconds());
    ask(&app, EMAIL).await.assert_redirect();
    let sent = links(&mail, 2).await;

    assert_refused(&app, EMAIL, token(&sent[0])).await;
    set_password(&app, EMAIL, token(&sent[1]), NEW_PASSWORD)
        .await
        .assert_redirect_to("/login");
}

/// The rules of the firm come after the token: before, they would tell that the account exists.
#[laravel::test(app = recovery_app)]
async fn a_wrong_link_gets_the_same_answer_with_and_without_an_account(app: Application) {
    let mail = mail::fake();
    ask(&app, EMAIL).await.assert_redirect();
    let link = links(&mail, 1).await.remove(0);
    for (email, token) in [
        (EMAIL, "inventado"),
        ("ninguem@example.test", "inventado"),
        ("admin@gammarogoncalves.com.br", token(&link)),
    ] {
        assert_refused(&app, email, token).await;
    }
    login(&app, "password").await.assert_redirect_to("/erp");
}

#[laravel::test(app = recovery_app)]
async fn the_pages_keep_out_of_caches_and_tell_other_sites_nothing(app: Application) {
    for (path, component) in [
        ("/esqueci-senha", "Auth/ForgotPassword"),
        ("/redefinir-senha", "Auth/ResetPassword"),
    ] {
        let page = app.get(path).await;
        page.assert_ok()
            .assert_header("cache-control", "private, no-store")
            .assert_header("referrer-policy", "same-origin")
            .assert_inertia()
            .component(component);
    }
}

/// Guessing a token over the network: ten tries a minute from one client.
#[laravel::test(app = recovery_app)]
async fn one_client_tries_few_links(app: Application) {
    for _ in 0..10 {
        assert_refused(&app, EMAIL, "inventado").await;
    }
    set_password(&app, "outra@example.test", "inventado", NEW_PASSWORD)
        .await
        .assert_status(429);
}
