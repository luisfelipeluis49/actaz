//! `listar_prazos_abertos`: open deadlines over every visible case, with the dates exactly as stored.

use super::{Desk, WEDNESDAY, assert_not_disclosed, listed_and_restricted, sealed_case, setup_firm_and_admin};
use crate::common::members::member_with_permissions;
use crate::common::parse::{date, instant};
use app::models::{Deadline, Firm, LegalCase};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const TOOL: &str = "listar_prazos_abertos";

/// A deadline with its internal and its fatal date.
async fn seed_deadline(case: &LegalCase, title: &str, dates: (&str, &str)) -> laravel::Result<Deadline> {
    create!(Deadline::factory() {
        firm_id: case.firm_id,
        legal_case_id: case.id,
        title: title.to_string(),
        soft_deadline: date(dates.0),
        fatal_deadline: date(dates.1),
    })
    .await
}

fn titles(result: &Value) -> Vec<&str> {
    let deadlines = result["deadlines"].as_array().expect("deadlines");
    deadlines
        .iter()
        .filter_map(|deadline| deadline["title"].as_str())
        .collect()
}

#[laravel::test]
async fn lists_overdue_and_coming_deadlines_as_stored(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, title: "Execução fiscal".to_string() }).await?;
    let overdue = seed_deadline(&case, "Réplica", ("2029-03-08", "2029-03-12")).await?;
    seed_deadline(&case, "Contestação", ("2029-03-15", "2029-03-19")).await?;
    seed_deadline(&case, "Apelação", ("2029-03-20", "2029-03-28")).await?;
    seed_deadline(&case, "Distante", ("2029-04-20", "2029-04-25")).await?;
    let mut met = seed_deadline(&case, "Cumprido", ("2029-03-15", "2029-03-16")).await?;
    update!(met {
        completed_at: Some(instant("2029-03-13T12:00:00Z"))
    })
    .await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({})).await?;
    let result = &output.result;
    // "Apelação" is listed because its internal date falls in the period, before the fatal one.
    assert_eq!(titles(result), ["Réplica", "Contestação", "Apelação"]);
    assert_eq!(
        (&result["today"], &result["until"]),
        (&json!("2029-03-14"), &json!("2029-03-21"))
    );
    let first = &result["deadlines"][0];
    assert_eq!(first["source_ref"], format!("prazo:{}", overdue.id));
    assert_eq!(first["soft_deadline"], "2029-03-08");
    assert_eq!(first["fatal_deadline"], "2029-03-12");
    assert_eq!(first["overdue"], true);
    assert_eq!(first["case_title"], "Execução fiscal");
    assert_eq!(result["deadlines"][1]["overdue"], false);
    assert_eq!(output.touched_case_ids, [case.id]);
    assert_eq!(output.citations[0].href, format!("/erp/juridico/prazos/{}", overdue.id));

    let output = desk.expect("ok", TOOL, json!({ "days": 60 })).await?;
    assert_eq!(titles(&output.result).len(), 4);
    Ok(())
}

#[laravel::test]
async fn deadlines_of_sealed_cases_are_only_counted(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let sealed = sealed_case(firm.id).await?;
    seed_deadline(&sealed, "Prazo reservado", ("2029-03-15", "2029-03-16")).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(output.result["deadlines"], json!([]));
    assert_eq!(listed_and_restricted(&output), (0, 1));
    assert_not_disclosed(&output, &["Prazo reservado", "2029-03-16"]);
    assert!(output.touched_case_ids.is_empty());
    Ok(())
}

/// What the user may not see is not even counted.
#[laravel::test]
async fn hidden_cases_and_other_firms_are_neither_listed_nor_counted(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let sealed = sealed_case(firm.id).await?;
    let reserved = create!(LegalCase::factory() {
        firm_id: firm.id,
        confidentiality_level: "confidencial".to_string(),
        responsible_user_id: Some(admin.id),
    })
    .await?;
    let other_firm = create!(Firm::factory() {}).await?;
    let foreign = create!(LegalCase::factory() { firm_id: other_firm.id }).await?;
    for case in [&sealed, &reserved, &foreign] {
        seed_deadline(case, "Prazo alheio", ("2029-03-15", "2029-03-16")).await?;
    }
    let member = member_with_permissions(&firm, &["agentes.usar", "law.cases.view"]).await?;
    let desk = Desk::open(&firm, &member).await?;

    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(listed_and_restricted(&output), (0, 0));
    assert_not_disclosed(&output, &["Prazo alheio"]);
    Ok(())
}

#[laravel::test]
async fn the_number_of_days_and_the_permission_are_checked(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let desk = Desk::open(&firm, &admin).await?;
    for days in [0, -3, 61] {
        let output = desk.expect("error", TOOL, json!({ "days": days })).await?;
        assert_eq!(output.result["error"], "Informe days entre 1 e 60.");
    }

    let outsider = member_with_permissions(&firm, &["agentes.usar", "agenda.view"]).await?;
    let desk = Desk::open(&firm, &outsider).await?;
    desk.expect("denied", TOOL, json!({})).await?;
    Ok(())
}
