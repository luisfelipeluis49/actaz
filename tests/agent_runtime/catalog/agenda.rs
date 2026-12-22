//! `listar_agenda`: the user's own week, merged by the agenda module, without the items of sealed cases.

use super::{Desk, WEDNESDAY, assert_not_disclosed, listed_and_restricted, sealed_case, setup_firm_and_admin};
use crate::common::members::member_with_permissions;
use crate::common::parse::{date, instant};
use app::models::{Appointment, Deadline, ExpertExamination, Firm, Hearing, LegalCase, Task};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const TOOL: &str = "listar_agenda";

/// One item of each kind in the week, all of them `user_id`'s. All but the appointment are about the case.
async fn seed_week(firm_id: i64, user_id: i64, case_id: i64) -> laravel::Result<()> {
    create!(Appointment::factory() {
        firm_id: firm_id,
        title: "Reunião de alinhamento".to_string(),
        responsible_user_id: Some(user_id),
        starts_at: instant("2029-03-15T17:00:00Z"),
        ends_at: instant("2029-03-15T18:00:00Z"),
        location: Some("Sala 2".to_string()),
        notes: Some("Senha da sala: 9911".to_string()),
    })
    .await?;
    create!(Task::factory() {
        firm_id: firm_id,
        title: "Juntar comprovantes".to_string(),
        assignee_id: Some(user_id),
        legal_case_id: Some(case_id),
        due_on: Some(date("2029-03-16")),
    })
    .await?;
    seed_court_days(firm_id, user_id, case_id).await
}

/// A hearing, an examination and a deadline of the case, on three days of the same week.
pub(super) async fn seed_court_days(firm_id: i64, user_id: i64, case_id: i64) -> laravel::Result<()> {
    create!(Hearing::factory() {
        firm_id: firm_id,
        legal_case_id: case_id,
        responsible_user_id: Some(user_id),
        starts_at: instant("2029-03-19T13:30:00Z"),
    })
    .await?;
    create!(ExpertExamination::factory() {
        firm_id: firm_id,
        legal_case_id: case_id,
        responsible_user_id: Some(user_id),
        examination_at: Some(instant("2029-03-20T12:00:00Z")),
    })
    .await?;
    create!(Deadline::factory() {
        firm_id: firm_id,
        legal_case_id: case_id,
        assignee_id: Some(user_id),
        title: "Contestação".to_string(),
        soft_deadline: date("2029-03-21"),
        fatal_deadline: date("2029-03-23"),
    })
    .await?;
    Ok(())
}

fn types_and_days(result: &Value) -> Vec<(String, String, String)> {
    let text = |item: &Value, field: &str| item[field].as_str().expect("text").to_string();
    let items = result["items"].as_array().expect("items");
    items
        .iter()
        .map(|item| (text(item, "type"), text(item, "date"), text(item, "weekday")))
        .collect()
}

#[laravel::test]
async fn lists_the_users_week_with_its_sources(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, title: "Ação de despejo".to_string() }).await?;
    seed_week(firm.id, admin.id, case.id).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({})).await?;
    let result = &output.result;
    assert_eq!(
        (&result["from"], &result["to"]),
        (&json!("2029-03-14"), &json!("2029-03-21"))
    );
    let expected = [
        ("compromisso", "2029-03-15", "quinta-feira"),
        ("tarefa", "2029-03-16", "sexta-feira"),
        ("audiencia", "2029-03-19", "segunda-feira"),
        ("pericia", "2029-03-20", "terça-feira"),
        ("prazo", "2029-03-21", "quarta-feira"),
    ]
    .map(|(kind, day, weekday)| (kind.to_string(), day.to_string(), weekday.to_string()));
    assert_eq!(types_and_days(result), expected);
    let counts = json!([result["total"], result["truncated"], result["restricted_count"]]);
    assert_eq!(counts, json!([5, false, 0]));

    let appointment = &result["items"][0];
    assert_eq!(appointment["start_time"], "14:00");
    assert_eq!(appointment["location"], "Sala 2");
    let deadline = &result["items"][4];
    assert_eq!(deadline["deadline_date"], "soft");
    assert_eq!(deadline["case_title"], "Ação de despejo");
    // Notes and meeting links may hold anything a person typed.
    assert_not_disclosed(&output, &["9911", "videoconferencia"]);
    let keys: Vec<&str> = output.citations.iter().map(|citation| citation.kind.as_str()).collect();
    assert_eq!(
        keys,
        ["compromisso", "tarefa", "audiencia", "pericia", "prazo", "processo"]
    );
    Ok(())
}

#[laravel::test]
async fn items_of_sealed_cases_are_only_counted(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let sealed = sealed_case(firm.id).await?;
    seed_week(firm.id, admin.id, sealed.id).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({})).await?;
    // Only the appointment, which is linked to no case, is described.
    assert_eq!(listed_and_restricted(&output), (1, 4));
    assert_not_disclosed(
        &output,
        &["Juntar comprovantes", "Contestação", "2029-03-19", "2029-03-20"],
    );
    assert!(output.touched_case_ids.is_empty());
    Ok(())
}

#[laravel::test]
async fn other_peoples_items_and_other_firms_are_left_out(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    let other_firm = create!(Firm::factory() {}).await?;
    let other_case = create!(LegalCase::factory() { firm_id: other_firm.id }).await?;
    seed_week(other_firm.id, admin.id, other_case.id).await?;
    let colleague = member_with_permissions(&firm, &["agentes.usar", "agenda.view"]).await?;
    seed_week(firm.id, colleague.id, case.id).await?;

    let desk = Desk::open(&firm, &admin).await?;
    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(output.result["items"], json!([]));

    // Without `law.cases.view` the colleague's own agenda has only what is linked to no case.
    let desk = Desk::open(&firm, &colleague).await?;
    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(types_and_days(&output.result).len(), 1);
    assert_eq!(output.result["items"][0]["type"], "compromisso");
    Ok(())
}

#[laravel::test]
async fn the_period_and_the_permission_are_checked(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    seed_week(firm.id, admin.id, case.id).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let one_day = json!({ "from": "2029-03-16", "to": "2029-03-16" });
    let output = desk.expect("ok", TOOL, one_day).await?;
    assert_eq!(output.result["total"], 1);
    let longest = json!({ "from": "2029-03-14", "to": "2029-04-14" });
    let output = desk.expect("ok", TOOL, longest).await?;
    assert_eq!(output.result["total"], 6, "the fatal date is in the period now");
    for arguments in [
        json!({ "from": "2029-03-14", "to": "2029-04-15" }),
        json!({ "from": "2029-03-14", "to": "2029-03-13" }),
        json!({ "from": "sexta" }),
        json!({ "to": "16/03/2029" }),
    ] {
        desk.expect("error", TOOL, arguments).await?;
    }

    let outsider = member_with_permissions(&firm, &["agentes.usar", "law.cases.view"]).await?;
    let desk = Desk::open(&firm, &outsider).await?;
    desk.expect("denied", TOOL, json!({})).await?;
    Ok(())
}
