//! Somebody whose access to their only firm ended. Their sessions end at once, so their next page is the login; it says
//! what happened, but only to a person who proves the password and the second factor (#519, ADR 0062).

use app::models::FirmUser;
use app::services::user_lifecycle;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use super::security_settings::{current_code, enable_two_factor};
use super::{EMAIL, assert_signed_out, default_sessions, join_another_firm, sign_in, user};
use crate::common::members::seeded_user;

const WRONG: &str = "Essas credenciais não correspondem aos nossos registros.";
const SUSPENDED: &str = "O seu acesso ao escritório está suspenso. Para saber o motivo ou voltar a entrar, fale com um \
                         administrador do escritório.";

async fn suspend(member: &FirmUser) -> laravel::Result<()> {
    let admin = seeded_user("admin@gammarogoncalves.com.br").await?;
    user_lifecycle::suspend_member(member.firm_id, admin.id, member.id, member.revision, "Motivo reservado").await
}

async fn only_membership() -> laravel::Result<FirmUser> {
    Ok(FirmUser::active_for_user(user().await?.id).await?.expect("active"))
}

async fn try_login(app: &Application, email: &str, password: &str) -> TestResponse {
    app.post("/login")
        .form([("email", email), ("password", password)])
        .await
}

/// The login page that a browser shows after `answer`.
async fn login_page_says(app: &Application, answer: &TestResponse, message: &str) {
    answer.assert_redirect_to("/login");
    app.get("/login")
        .with_cookies_from(answer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("status", message);
}

#[laravel::test(app = default_sessions)]
async fn a_suspended_person_reads_it_after_the_right_password(app: Application) -> laravel::Result<()> {
    let device = sign_in(&app, true).await;
    suspend(&only_membership().await?).await?;
    // The next click: no session is left, so no page can say more than "sign in".
    assert_signed_out(&app, &device).await;

    let told = try_login(&app, EMAIL, "password").await;
    told.assert_invalid_messages(&[("email", SUSPENDED)]);
    told.assert_dont_see("Motivo reservado");
    assert_signed_out(&app, &told).await;
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn with_a_wrong_password_nobody_learns_of_the_suspension(app: Application) -> laravel::Result<()> {
    suspend(&only_membership().await?).await?;
    for email in [EMAIL, "ninguem@example.test"] {
        try_login(&app, email, "Senha-Errada-1")
            .await
            .assert_invalid_messages(&[("email", WRONG)]);
    }
    Ok(())
}

/// A thief with the password alone learns nothing about the access.
#[laravel::test(app = default_sessions)]
async fn the_second_factor_comes_before_the_message(app: Application) -> laravel::Result<()> {
    let device = sign_in(&app, false).await;
    enable_two_factor(&app, &device).await?;
    db::query!("UPDATE user_two_factor SET last_used_step = NULL")
        .update()
        .await?;
    suspend(&only_membership().await?).await?;

    let waiting = try_login(&app, EMAIL, "password").await;
    waiting.assert_redirect_to("/login/2fa");
    app.post("/login/2fa")
        .with_cookies_from(&waiting)
        .form([("code", "000000")])
        .await
        .assert_invalid_messages(&[("code", "Código de verificação ou código de recuperação inválido.")]);
    let told = send_code(&app, &waiting).await?;
    login_page_says(&app, &told, SUSPENDED).await;
    assert_signed_out(&app, &told).await;
    Ok(())
}

async fn send_code(app: &Application, waiting: &TestResponse) -> laravel::Result<TestResponse> {
    let code = current_code().await?;
    let answer = app
        .post("/login/2fa")
        .with_cookies_from(waiting)
        .form([("code", code)])
        .await;
    Ok(answer)
}

/// The access to the first firm ends while the login waits for its code.
#[laravel::test(app = default_sessions)]
async fn a_login_that_waits_for_its_code_enters_only_a_firm_that_is_still_open(
    app: Application,
) -> laravel::Result<()> {
    let device = sign_in(&app, false).await;
    enable_two_factor(&app, &device).await?;
    db::query!("UPDATE user_two_factor SET last_used_step = NULL")
        .update()
        .await?;
    let first = only_membership().await?;
    let second = join_another_firm(first.user_id).await?;

    let waiting = try_login(&app, EMAIL, "password").await;
    suspend(&first).await?;
    let entered = send_code(&app, &waiting).await?;
    entered
        .assert_redirect_to("/erp")
        .assert_session_has("current_firm_id", second.firm_id);
    app.get("/erp").with_cookies_from(&entered).await.assert_ok();
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn an_invited_person_and_a_deleted_account_read_what_to_do(app: Application) -> laravel::Result<()> {
    let member = only_membership().await?;
    db::query!("UPDATE firm_user SET active = false, status = 'convidado' WHERE id = {member.id}")
        .update()
        .await?;
    let invited = try_login(&app, EMAIL, "password").await;
    invited.assert_invalid(&["email"]);
    login_form_shows(&app, &invited, "aceita o convite").await;

    db::query!("UPDATE users SET deleted_at = now() WHERE id = {member.user_id}")
        .update()
        .await?;
    let deleted = try_login(&app, EMAIL, "password").await;
    login_form_shows(&app, &deleted, "terminou").await;
    Ok(())
}

async fn login_form_shows(app: &Application, answer: &TestResponse, part: &str) {
    let page = app.get("/login").with_cookies_from(answer).await;
    page.assert_ok().assert_see(part);
}
