//! `listar_audiencias`: hearings and expert examinations of the visible cases, whoever is responsible for them.

use super::agenda::seed_court_days;
use super::{Desk, WEDNESDAY, assert_not_disclosed, listed_and_restricted, sealed_case, setup_firm_and_admin};
use crate::common::members::member_with_permissions;
use crate::common::parse::instant;
use app::models::{Firm, LegalCase};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const TOOL: &str = "listar_audiencias";

fn types(result: &Value) -> Vec<&str> {
    let items = result["items"].as_array().expect("items");
    items.iter().filter_map(|item| item["type"].as_str()).collect()
}

#[laravel::test]
async fn lists_the_court_days_of_the_whole_firm(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let colleague = member_with_permissions(&firm, &["law.cases.view"]).await?;
    let mine = create!(LegalCase::factory() { firm_id: firm.id, title: "Ação de despejo".to_string() }).await?;
    let theirs = create!(LegalCase::factory() { firm_id: firm.id, title: "Divórcio".to_string() }).await?;
    seed_court_days(firm.id, admin.id, mine.id).await?;
    seed_court_days(firm.id, colleague.id, theirs.id).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({})).await?;
    // The deadlines of the same week are not court events.
    assert_eq!(types(&output.result), ["audiencia", "audiencia", "pericia", "pericia"]);
    assert_eq!(output.result["items"][0]["date"], "2029-03-19");
    assert_eq!(output.result["items"][0]["start_time"], "10:30");
    let kinds: Vec<&str> = output.citations.iter().map(|citation| citation.kind.as_str()).collect();
    assert_eq!(
        kinds,
        ["audiencia", "audiencia", "pericia", "pericia", "processo", "processo"]
    );

    let of_one_case = desk.expect("ok", TOOL, json!({ "legal_case_id": theirs.id })).await?;
    assert_eq!(types(&of_one_case.result), ["audiencia", "pericia"]);
    assert_eq!(of_one_case.result["items"][0]["case_title"], "Divórcio");
    let only_mine = desk.expect("ok", TOOL, json!({ "only_mine": true })).await?;
    assert_eq!(types(&only_mine.result), ["audiencia", "pericia"]);
    assert_eq!(only_mine.result["items"][0]["case_title"], "Ação de despejo");
    Ok(())
}

#[laravel::test]
async fn sealed_hidden_and_foreign_cases_stay_out(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let sealed = sealed_case(firm.id).await?;
    seed_court_days(firm.id, admin.id, sealed.id).await?;
    let other_firm = create!(Firm::factory() {}).await?;
    let foreign = create!(LegalCase::factory() { firm_id: other_firm.id }).await?;
    seed_court_days(other_firm.id, admin.id, foreign.id).await?;

    let desk = Desk::open(&firm, &admin).await?;
    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(listed_and_restricted(&output), (0, 2));
    assert_not_disclosed(&output, &["2029-03-19", "2029-03-20"]);
    desk.expect("sealed_placeholder", TOOL, json!({ "legal_case_id": sealed.id }))
        .await?;
    desk.expect("not_found", TOOL, json!({ "legal_case_id": foreign.id }))
        .await?;

    // The member is not on the sealed case's list, so not even the count tells them about it.
    let member = member_with_permissions(&firm, &["agentes.usar", "law.cases.view"]).await?;
    let desk = Desk::open(&firm, &member).await?;
    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(listed_and_restricted(&output), (0, 0));
    desk.expect("not_found", TOOL, json!({ "legal_case_id": sealed.id }))
        .await?;
    Ok(())
}

#[laravel::test]
async fn the_period_and_the_permission_are_checked(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let desk = Desk::open(&firm, &admin).await?;
    desk.expect("ok", TOOL, json!({ "from": "2029-03-01", "to": "2029-05-30" }))
        .await?;
    for arguments in [
        json!({ "from": "2029-03-01", "to": "2029-05-31" }),
        json!({ "from": "2029-03-20", "to": "2029-03-19" }),
        json!({ "from": "segunda" }),
    ] {
        desk.expect("error", TOOL, arguments).await?;
    }
    let outsider = member_with_permissions(&firm, &["agentes.usar", "agenda.view"]).await?;
    let desk = Desk::open(&firm, &outsider).await?;
    desk.expect("denied", TOOL, json!({})).await?;
    Ok(())
}
