use app::models::User;
use app::services::demo_account_check::{self, DEMO_ACCOUNTS, DEMO_PASSWORD, Outcome};
use laravel::config::app::Environment;
use laravel::db;
use laravel::model::update;
use laravel::testing::prelude::*;

use super::args;

async fn serving() -> laravel::Result<Outcome> {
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
    assert_eq!(serving().await?, Outcome::Checked(4));
    let error = demo_account_check::refuse(serving().await?)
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
        assert_eq!(serving().await?, Outcome::Checked(DEMO_ACCOUNTS.len() - index));
        let mut user = demo_user(index).await?;
        update!(user {
            password: "outra-senha-longa"
        })
        .await?;
    }
    assert_eq!(serving().await?, Outcome::Checked(0));
    demo_account_check::refuse(serving().await?)
}

/// The remedy as the operator copies it from docs/deploy.md, also for an address that was typed in capitals.
#[laravel::test]
async fn the_documented_remedy_closes_every_account_that_the_check_finds(_: Application) -> laravel::Result<()> {
    db::query!("UPDATE users SET email = upper(email) WHERE email LIKE 'autonomo@%'")
        .update()
        .await?;
    assert_eq!(serving().await?, Outcome::Checked(4));
    let guide = include_str!("../../docs/deploy.md");
    let section = guide.split_once("## Demo accounts").expect("section").1;
    let remedy = section.split("```sql").nth(1).and_then(|rest| rest.split("```").next());
    let remedy = remedy.expect("remedy").trim().trim_end_matches(';');
    db::transaction(async |tx| tx.query(remedy).update().await).await?;
    assert_eq!(serving().await?, Outcome::Checked(0));
    Ok(())
}

#[laravel::test]
async fn a_misspelled_production_is_checked_too(_: Application) -> laravel::Result<()> {
    for name in ["prod", "Production"] {
        let outcome = demo_account_check::run(name.parse().expect("never fails"), &args(&["serve"])).await?;
        assert_eq!(outcome, Outcome::Checked(4), "{name}");
    }
    Ok(())
}

#[laravel::test]
async fn commands_and_other_environments_are_not_checked(_: Application) -> laravel::Result<()> {
    for command in ["migrate", "db:seed", "firm:create", "queue:work"] {
        let outcome = demo_account_check::run(Environment::Production, &args(&[command])).await?;
        assert_eq!(outcome, Outcome::Skipped, "{command}");
    }
    for environment in [Environment::Local, Environment::Testing, Environment::Staging] {
        let outcome = demo_account_check::run(environment, &args(&["serve"])).await?;
        assert_eq!(outcome, Outcome::Skipped);
    }
    Ok(())
}
