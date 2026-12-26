//! The first two visits of a firm at the same moment (#519). Both find no row and both add one: the second connection
//! holds its new row until the page waits for it.

use app::models::User;
use laravel::db::{self, AssertSqlSafe};
use laravel::testing::prelude::*;

use super::setup_fixture;
use crate::common::second_connection::{commit, own_pid, second, until_it_waits};

async fn assert_opens_together(app: &Application, admin: &User, firm_id: i64, page: Page) -> laravel::Result<()> {
    second()?
        .query(AssertSqlSafe(format!(
            "INSERT INTO {} (firm_id) VALUES ($1)",
            page.table
        )))
        .bind(firm_id)
        .statement()
        .await?;
    let pid = own_pid().await?;
    let other_visit = async {
        until_it_waits(pid).await?;
        commit(second()?).await
    };
    let visit = async { app.get(page.path).acting_as(admin).await };

    let (answer, other_visit) = tokio::join!(visit, other_visit);

    other_visit?;
    answer.assert_ok();
    let rows = db::default_connection()?.query(AssertSqlSafe(format!(
        "SELECT count(*) FROM {} WHERE firm_id = $1",
        page.table
    )));
    assert_eq!(rows.bind(firm_id).scalar::<i64>().await?, Some(1));
    Ok(())
}

struct Page {
    path: &'static str,
    table: &'static str,
}

#[laravel::test]
async fn two_first_visits_open_the_security_pages(app: Application) -> laravel::Result<()> {
    let (firm_a, firm_b, admin_a, _, _, admin_b) = Box::pin(setup_fixture()).await?;
    commit(db::default_connection()?).await?;
    let table = "firm_security_policies";

    let policy = Page {
        path: "/adm/seguranca",
        table,
    };
    Box::pin(assert_opens_together(&app, &admin_a, firm_a.id, policy)).await?;
    let posture = Page {
        path: "/adm/seguranca/postura",
        table,
    };
    Box::pin(assert_opens_together(&app, &admin_b, firm_b.id, posture)).await
}

#[laravel::test]
async fn two_first_visits_open_the_data_protection_page(app: Application) -> laravel::Result<()> {
    let (firm, _, admin, ..) = Box::pin(setup_fixture()).await?;
    commit(db::default_connection()?).await?;
    let page = Page {
        path: "/adm/lgpd/governanca",
        table: "lgpd_governance_records",
    };
    Box::pin(assert_opens_together(&app, &admin, firm.id, page)).await
}
