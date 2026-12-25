use app::models::User;
use app::services::demo_account_check::{self, DEMO_ACCOUNTS, DEMO_PASSWORD, Outcome};
use laravel::config::app::Environment;
use laravel::db;
use laravel::model::update;
use laravel::testing::prelude::*;

use super::args;

async fn serving() -> Outcome {
    demo_account_check::run(Environment::Production, &args(&["serve"])).await
}

async fn demo_user(index: usize) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(DEMO_ACCOUNTS[index].email))
        .first_or_fail()
        .await
}

#[laravel::test]
async fn the_seeded_accounts_stop_a_production_server(_: Application) -> laravel::Result<()> {
    assert_eq!(serving().await, Outcome::Checked(4));
    let error = demo_account_check::refuse(serving().await)
        .expect_err("refused")
        .to_string();
    assert!(
        error.contains("4 demo account") && error.contains("docs/deploy.md"),
        "{error}"
    );
    assert!(
        !error.contains(&format!("{DEMO_PASSWORD}\"")) && !error.contains('$'),
        "{error}"
    );
    Ok(())
}

#[laravel::test]
async fn one_open_account_is_enough_and_a_new_password_closes_it(_: Application) -> laravel::Result<()> {
    for index in 0..DEMO_ACCOUNTS.len() {
        assert_eq!(serving().await, Outcome::Checked(DEMO_ACCOUNTS.len() - index));
        let mut user = demo_user(index).await?;
        update!(user {
            password: "outra-senha-longa"
        })
        .await?;
    }
    assert_eq!(serving().await, Outcome::Checked(0));
    demo_account_check::refuse(serving().await)
}

#[laravel::test]
async fn an_account_that_cannot_sign_in_does_not_count(_: Application) -> laravel::Result<()> {
    // The remedy of docs/deploy.md, "Demo accounts".
    db::query!(
        "UPDATE firm_user SET active = false, status = 'suspenso', suspended_at = now()
         WHERE user_id IN (SELECT id FROM users WHERE email LIKE '%@gammarogoncalves.com.br')"
    )
    .update()
    .await?;
    assert_eq!(serving().await, Outcome::Checked(0));
    Ok(())
}

#[laravel::test]
async fn commands_and_other_environments_are_not_checked(_: Application) -> laravel::Result<()> {
    for command in ["migrate", "db:seed", "firm:create", "queue:work"] {
        let outcome = demo_account_check::run(Environment::Production, &args(&[command])).await;
        assert_eq!(outcome, Outcome::Skipped, "{command}");
    }
    for environment in [Environment::Local, Environment::Testing] {
        let outcome = demo_account_check::run(environment, &args(&["serve"])).await;
        assert_eq!(outcome, Outcome::Skipped);
    }
    Ok(())
}
