use app::models::{Firm, StagnationRule, User};
use app::seeders;
use laravel::config::app::Environment;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::all_rows;

/// A migrated database without the demo firm, as a server has after its first `db:seed --force`.
fn without_demo() -> Application {
    app::testing::configure().seed_once(seeders::reference_data).create()
}

fn servers() -> [Environment; 4] {
    ["production", "staging", "prod", "Local"].map(|name| name.parse().expect("never fails"))
}

#[laravel::test(app = without_demo)]
async fn no_server_gets_a_firm_or_a_user(_: Application) -> laravel::Result<()> {
    for environment in servers() {
        seeders::seed_for(&environment).await?;
        assert_eq!(Firm::query().count().await?, 0, "{environment:?}");
        assert_eq!(User::query().count().await?, 0, "{environment:?}");
    }
    let rows = all_rows().await?;
    for table in [
        "profiles",
        "permissions",
        "profile_permission",
        "courts",
        "calendar_entries",
    ] {
        assert!(rows[table] > 0, "{table} is reference data");
    }
    Ok(())
}

#[laravel::test(app = without_demo)]
async fn a_second_run_changes_nothing(_: Application) -> laravel::Result<()> {
    create!(Firm::factory() {}).await?;
    seeders::seed_for(&Environment::Production).await?;
    let before = all_rows().await?;
    seeders::seed_for(&Environment::Production).await?;
    assert_eq!(all_rows().await?, before);
    Ok(())
}

#[laravel::test(app = without_demo)]
async fn local_and_testing_get_the_demo_firm(_: Application) -> laravel::Result<()> {
    for environment in [Environment::Local, Environment::Testing] {
        seeders::seed_for(&environment).await?;
        assert_eq!(Firm::query().count().await?, 1);
        assert_eq!(User::query().count().await?, 4);
    }
    Ok(())
}

/// What a deploy still has to do for the firms of a server: new permissions and new defaults, but no decision undone.
#[laravel::test(app = without_demo)]
async fn a_deploy_adds_what_a_new_version_brings(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    seeders::seed_for(&Environment::Production).await?;
    let complete = all_rows().await?;
    db::query!(
        "DELETE FROM profile_permission WHERE permission_id = (SELECT id FROM permissions WHERE key = 'agenda.view')"
    )
    .delete()
    .await?;
    db::query!("DELETE FROM finance_categories WHERE firm_id = {firm.id} AND code = 'tarifas_bancarias'")
        .delete()
        .await?;
    db::query!("DELETE FROM intake_checklist_templates WHERE firm_id = {firm.id}")
        .delete()
        .await?;

    seeders::seed_for(&Environment::Production).await?;

    assert_eq!(all_rows().await?, complete);
    let rules = StagnationRule::query().filter(StagnationRule::firm_id.eq(firm.id));
    assert_eq!(rules.count().await?, 0, "an administrator may have deleted the rule");
    Ok(())
}
