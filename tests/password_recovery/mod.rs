//! "Esqueci minha senha" of the staff, seen by its owner and by an attacker (#519, ADR 0062).
//!
//! These tests sign in through `/login` with the real default session driver, like `tests/session_ending/`.

use std::time::Duration;

use app::mail::OutboxPlainMail;
use app::models::{FirmUser, User};
use laravel::db;
use laravel::mail::MailFake;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

mod after_reset;
mod asking;
mod browser_in_use;
mod links;
mod open_links;

const EMAIL: &str = "autonomo@gammarogoncalves.com.br";
const NEW_PASSWORD: &str = "Outra-Senha-2026";
const ADDRESS: &str = "https://silvasouza.example.test";

/// Tokens and limits in the database, as in production: that a link works once depends on the store.
fn recovery_app() -> Application {
    app::testing::configure()
        .with_env("CACHE_STORE", "database")
        .with_env("SESSION_DRIVER", "")
        .with_env("APP_URL", "https://erp.actaz.test")
        .create()
}

async fn user() -> laravel::Result<User> {
    User::query().filter(User::email.eq(EMAIL)).first_or_fail().await
}

async fn membership() -> laravel::Result<FirmUser> {
    Ok(FirmUser::active_for_user(user().await?.id)
        .await?
        .expect("active membership"))
}

/// Gives the firm of the seeded members an address of its own.
async fn give_the_firm_an_address() -> laravel::Result<()> {
    let firm_id = membership().await?.firm_id;
    db::query!("UPDATE firms SET domain = 'silvasouza.example.test' WHERE id = {firm_id}")
        .update()
        .await?;
    Ok(())
}

async fn set_status(member: &FirmUser, status: &str) -> laravel::Result<()> {
    let active = status == "ativo";
    db::query!("UPDATE firm_user SET active = {active}, status = {status} WHERE id = {member.id}")
        .update()
        .await?;
    Ok(())
}

/// Each request comes from its own IP address, so that only the limit per e-mail address counts.
async fn ask(app: &Application, email: &str) -> TestResponse {
    static NEXT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);
    let last = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    app.post("/esqueci-senha")
        .with_ip([198, 51, 100, last])
        .form([("email", email)])
        .await
}

fn is_link(mail: &str) -> bool {
    mail.contains("/redefinir-senha#")
}

/// The links sent so far, in order. The mail leaves after the answer, so this waits for `count` of them, and then a
/// moment more, to see one too many.
async fn links(mail: &MailFake, count: usize) -> Vec<String> {
    let sent = || {
        let mails = mail.sent::<OutboxPlainMail>();
        let bodies = mails.iter().map(|sent| sent.mailable().body.clone());
        bodies.filter(|body| is_link(body)).collect::<Vec<_>>()
    };
    for _ in 0..200 {
        if sent().len() >= count {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let bodies = sent();
    assert_eq!(bodies.len(), count, "{bodies:?}");
    let lines = bodies.iter().map(|body| body.lines().find(|line| is_link(line)));
    lines.map(|line| line.expect("the link").trim().to_owned()).collect()
}

/// The token of a link.
fn token(link: &str) -> &str {
    let secret = link.split_once('#').expect("a fragment").1;
    secret.split_once('.').expect("token and address").0
}

async fn set_password(app: &Application, email: &str, token: &str, password: &str) -> TestResponse {
    app.post("/redefinir-senha")
        .form([
            ("email", email),
            ("token", token),
            ("password", password),
            ("password_confirmation", password),
        ])
        .await
}

async fn login(app: &Application, password: &str) -> TestResponse {
    app.post("/login")
        .json(json!({ "email": EMAIL, "password": password, "remember": true }))
        .await
}
