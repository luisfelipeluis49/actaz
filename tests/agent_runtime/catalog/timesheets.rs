//! `resumo_horas`: the user's own hours by day, without what was done or for whom.

use super::{Desk, WEDNESDAY, assert_not_disclosed, sealed_case, setup_firm_and_admin};
use crate::common::members::member_with_permissions;
use crate::common::parse::instant;
use app::http::handlers::erp::timesheets::{NewEntry, create_entry};
use app::models::{LegalCase, User};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const TOOL: &str = "resumo_horas";

async fn log_hours(firm_id: i64, user: &User, case_id: i64, day: &str, minutes: &str) -> laravel::Result<()> {
    let entry = NewEntry::parse(case_id, Some(day), Some(minutes), Some("Pesquisa reservada"), None)?;
    db::transaction(async |_| create_entry(user, firm_id, &entry).await).await?;
    Ok(())
}

#[laravel::test]
async fn sums_the_users_own_days(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    let sealed = sealed_case(firm.id).await?;
    let colleague = member_with_permissions(&firm, &["agentes.usar", "law.cases.view", "timesheet.log"]).await?;
    log_hours(firm.id, &admin, case.id, "2029-03-14", "90").await?;
    log_hours(firm.id, &admin, case.id, "2029-03-12", "30").await?;
    // Hours on a sealed case the user works on count, as on their timesheet: only the total leaves here.
    log_hours(firm.id, &admin, sealed.id, "2029-03-12", "60").await?;
    log_hours(firm.id, &admin, case.id, "2029-03-07", "45").await?;
    log_hours(firm.id, &colleague, case.id, "2029-03-13", "480").await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({})).await?;
    let days = json!([
        { "date": "2029-03-12", "weekday": "segunda-feira", "hours": "1:30" },
        { "date": "2029-03-14", "weekday": "quarta-feira", "hours": "1:30" },
    ]);
    assert_eq!(output.result["days"], days);
    assert_eq!(output.result["total"], "3:00");
    assert_eq!(
        (&output.result["from"], &output.result["to"]),
        (&json!("2029-03-08"), &json!("2029-03-14"))
    );
    assert_not_disclosed(&output, &["Pesquisa", "EM_SEGREDO"]);
    assert!(output.touched_case_ids.is_empty());

    let month = desk.expect("ok", TOOL, json!({ "from": "2029-03-01" })).await?;
    assert_eq!(month.result["total"], "3:45");
    let desk = Desk::open(&firm, &colleague).await?;
    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(output.result["total"], "8:00");
    Ok(())
}

#[laravel::test]
async fn the_period_and_the_permission_are_checked(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let desk = Desk::open(&firm, &admin).await?;
    desk.expect("ok", TOOL, json!({ "from": "2028-12-14" })).await?;
    for arguments in [
        json!({ "from": "2028-12-13" }),
        json!({ "from": "2029-03-15" }),
        json!({ "to": "ontem" }),
    ] {
        desk.expect("error", TOOL, arguments).await?;
    }
    for missing in ["timesheet.log", "law.cases.view"] {
        let keys: Vec<&str> = ["agentes.usar", "timesheet.log", "law.cases.view"]
            .into_iter()
            .filter(|key| *key != missing)
            .collect();
        let outsider = member_with_permissions(&firm, &keys).await?;
        let desk = Desk::open(&firm, &outsider).await?;
        desk.expect("denied", TOOL, json!({})).await?;
    }
    Ok(())
}
