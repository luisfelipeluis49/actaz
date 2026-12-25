use app::models::{Firm, PublicSiteContent, StagnationRule, User};
use app::seeders;
use laravel::config::app::Environment;
use laravel::db;
use laravel::model::{create, update};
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

/// The texts of the demo website moved out of the code (#495). A demo database from before gets them back.
#[laravel::test]
async fn an_older_demo_firm_gets_its_website_content(_: Application) -> laravel::Result<()> {
    let mut firm = Firm::query().first_or_fail().await?;
    let content = firm.public_site_content.take();
    assert!(content.is_some(), "the demo firm has content");
    update!(firm {
        public_site_content: None,
        website_enabled: false
    })
    .await?;
    seeders::seed_for(&Environment::Testing).await?;
    let firm = Firm::find_or_fail(firm.id).await?;
    assert_eq!(firm.public_site_content, content);
    assert!(!firm.website_enabled, "the seeder does not turn a website on");
    Ok(())
}

/// Somebody saved the settings page before the seeder ran: the designed pages come back, the saved values stay.
#[laravel::test]
async fn the_demo_part_returns_without_undoing_a_save(_: Application) -> laravel::Result<()> {
    let mut firm = Firm::query().first_or_fail().await?;
    let content = firm.public_site_content.take().expect("the demo firm has content");
    let own = PublicSiteContent {
        revision: 1,
        phone: Some("+551134567890".to_owned()),
        address: None,
        ..content
    };
    let saved = PublicSiteContent {
        demo: None,
        ..own.clone()
    };
    update!(firm {
        public_site_content: Some(saved)
    })
    .await?;
    for _ in 0..2 {
        seeders::seed_for(&Environment::Testing).await?;
        assert_eq!(
            Firm::find_or_fail(firm.id).await?.public_site_content.as_ref(),
            Some(&own)
        );
    }
    Ok(())
}
