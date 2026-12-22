//! `listar_audiencias`: hearings and expert examinations of the visible cases, whoever is responsible for them.

use super::agenda::seed_court_days;
use super::{Desk, WEDNESDAY, assert_not_disclosed, listed_and_restricted, sealed_case, setup_firm_and_admin};
use crate::common::members::member_with_permissions;
use crate::common::parse::instant;
use app::models::{Firm, Hearing, LegalCase};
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

/// A question about one case must not say "none scheduled" because the hearing is more than a month away (#432).
#[laravel::test]
async fn a_single_case_is_searched_a_year_ahead(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    create!(Hearing::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        starts_at: instant("2029-05-11T14:00:00Z"),
    })
    .await?;
    let desk = Desk::open(&firm, &admin).await?;

    let of_the_firm = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(types(&of_the_firm.result), Vec::<&str>::new());
    assert_eq!(of_the_firm.result["to"], "2029-04-13");
    let of_the_case = desk.expect("ok", TOOL, json!({ "legal_case_id": case.id })).await?;
    assert_eq!(types(&of_the_case.result), ["audiencia"]);
    assert_eq!(of_the_case.result["to"], "2030-03-14");

    let two_years = json!({ "legal_case_id": case.id, "from": "2029-03-14", "to": "2031-03-14" });
    desk.expect("ok", TOOL, two_years).await?;
    let too_long = json!({ "legal_case_id": case.id, "from": "2029-03-14", "to": "2031-03-15" });
    desk.expect("error", TOOL, too_long).await?;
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
