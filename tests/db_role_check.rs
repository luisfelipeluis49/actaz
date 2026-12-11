use app::services::db_role_check::{self, Outcome, Verdict};
use laravel::config::app::Environment;
use laravel::testing::prelude::*;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

#[laravel::test]
async fn the_test_database_role_query_returns_a_row_that_feeds_the_decision(_app: Application) -> laravel::Result<()> {
    let role = db_role_check::current_role()
        .await?
        .expect("pg_roles has a row for current_user");
    let verdict = db_role_check::assess(role);
    assert_eq!(verdict == Verdict::Refuse, role.superuser);
    let outcome = db_role_check::run(Environment::Production, &args(&["serve"])).await?;
    assert_eq!(outcome, Outcome::Checked(verdict));
    Ok(())
}

#[laravel::test]
async fn nothing_is_enforced_for_local_testing_or_console_commands(_app: Application) -> laravel::Result<()> {
    for env in [Environment::Local, Environment::Testing] {
        assert_eq!(db_role_check::run(env, &args(&["serve"])).await?, Outcome::Skipped);
    }
    for command in ["migrate", "db:seed", "vault:sweep-orphans"] {
        let outcome = db_role_check::run(Environment::Production, &args(&[command])).await?;
        assert_eq!(outcome, Outcome::Skipped, "{command}");
    }
    Ok(())
}

#[laravel::test]
async fn the_booted_hook_does_not_stop_the_testing_app(_app: Application) -> laravel::Result<()> {
    db_role_check::boot_check().await
}
