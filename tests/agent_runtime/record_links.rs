//! Where the user finds the record an approved proposal created (#393, ADR 0083).

use super::proposals::{admin_proposal_specs, proposals_of_run, propose_all};
use super::seed::{Asks, BASE, Links, panel, seed_contact, seed_executed, seed_run, seed_session, seed_subtask, send};
use super::{app_with_gemini, setup_firm_and_admin};
use app::models::contact_interaction::ContactInteraction;
use app::models::{Appointment, Contact, LegalCase, Task};
use app::services::agent_runtime::SubagentType;
use app::services::agent_runtime::tools::execute_tool;
use app::services::agents::{FakeLlmProvider, ToolCall};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use serde_json::{Value, json};

#[laravel::test(app = app_with_gemini)]
async fn an_approved_proposal_links_to_the_page_of_its_record(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    let links = Links {
        case_id: Some(case.id),
        contact_id: None,
    };
    let session = seed_session(firm.id, admin.id, links).await?;
    let run = seed_run(&session, "running").await?;
    let step = seed_subtask(&run, "running").await?;
    let specs = admin_proposal_specs(case.id).split_off(1);
    propose_all(&admin, (firm.id, run.id, step.id), case.id, ("link", specs)).await?;

    let agenda = format!("/erp/juridico/agenda?legal_case_id={}", case.id);
    let expected = [agenda.as_str(), "/erp/juridico/documentos", "/erp/juridico/memoria"];
    for (index, (proposal, url)) in proposals_of_run(run.id).await?.iter().zip(expected).enumerate() {
        let path = format!("{BASE}/{}/propostas/{}/aprovar", session.id, proposal.id);
        let answer = send(&app, &admin, ("POST", &path), json!({}), Asks::Json).await;
        answer
            .assert_ok()
            .assert_json_path(&format!("run.proposals.{index}.executed_url"), url);
        app.get(url).acting_as(&admin).await.assert_ok();
    }
    Ok(())
}

async fn seed_interaction(firm_id: i64, contact: &Contact, author_id: i64) -> laravel::Result<ContactInteraction> {
    create!(ContactInteraction {
        firm_id: firm_id,
        contact_id: contact.id,
        author_user_id: Some(author_id),
        channel: Some("manual".to_string()),
        entry_point: Some("staff".to_string()),
        kind: "email".to_string(),
        direction: "entrada".to_string(),
        occurred_at: laravel::now().timestamp(),
        administrative: false,
        summary: Some("Retorno agendado.".to_string()),
    })
    .await
}

/// The record types the office tools add (#393, part 5) already have their page.
#[laravel::test(app = app_with_gemini)]
async fn office_records_link_to_the_agenda_the_contact_and_the_timesheet(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let contact = seed_contact(firm.id, "Cliente Do Retorno").await?;
    // 01:30 UTC on the 12th is still the evening of the 11th in São Paulo.
    let starts_at: Timestamp = "2027-01-12T01:30:00Z".parse()?;
    let appointment = create!(Appointment::factory() {
        firm_id: firm.id,
        area: "crm",
        starts_at: starts_at,
        ends_at: starts_at + SignedDuration::from_mins(30),
    })
    .await?;
    let interaction = seed_interaction(firm.id, &contact, admin.id).await?;
    let run = seed_run(&seed_session(firm.id, admin.id, Links::default()).await?, "completed").await?;
    seed_executed(&run, "appointment", appointment.id).await?;
    seed_executed(&run, "contact_interaction", interaction.id).await?;
    seed_executed(&run, "time_entry", 1).await?;
    seed_executed(&run, "Task", 999_999_999).await?;
    seed_executed(&run, "something_else", 1).await?;

    let shown = panel(&app, &admin).await["runs"][0]["proposals"].clone();
    let urls: Vec<Value> = shown
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["executed_url"].clone())
        .collect();
    let week = json!("/erp/crm/agenda?view=week&week=2027-01-11");
    let contact_page = json!(format!("/erp/crm/contacts/{}", contact.id));
    assert_eq!(
        urls,
        [week, contact_page, json!("/erp/horas"), Value::Null, Value::Null]
    );
    for url in urls.iter().filter_map(Value::as_str) {
        app.get(url).acting_as(&admin).await.assert_ok();
    }
    Ok(())
}

/// Approving the office proposal kinds through the HTTP handler creates each record and links to its page.
#[laravel::test(app = app_with_gemini)]
async fn http_approve_executes_office_proposals_and_task_with_area(app: Application) -> laravel::Result<()> {
    app.travel_to("2029-03-14T15:00:00Z".parse::<Timestamp>()?);
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let contact = seed_contact(firm.id, "Marina Prado").await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact.id) }).await?;
    let session = seed_session(firm.id, admin.id, Links::default()).await?;
    let run = seed_run(&session, "running").await?;
    let step = seed_subtask(&run, "running").await?;
    seed_office_proposals(&admin, (firm.id, run.id, step.id), case.id, contact.id).await?;

    let contact_url = format!("/erp/crm/contacts/{}", contact.id);
    let expected = [
        ("appointment", "/erp/juridico/agenda?view=week&week=2029-03-16"),
        ("contact_interaction", contact_url.as_str()),
        ("time_entry", "/erp/horas"),
        ("Task", "/erp/crm/agenda"),
    ];
    for (index, (proposal, (record_type, url))) in proposals_of_run(run.id).await?.iter().zip(expected).enumerate() {
        let path = format!("{BASE}/{}/propostas/{}/aprovar", session.id, proposal.id);
        let answer = send(&app, &admin, ("POST", &path), json!({}), Asks::Json).await;
        answer
            .assert_ok()
            .assert_json_path(&format!("run.proposals.{index}.executed_record_type"), record_type)
            .assert_json_path(&format!("run.proposals.{index}.executed_url"), url);
        app.get(url).acting_as(&admin).await.assert_ok();
    }
    let task = Task::query().filter(Task::firm_id.eq(firm.id)).first().await?.unwrap();
    assert_eq!((task.area.as_str(), task.legal_case_id), ("crm", None));
    Ok(())
}

async fn seed_office_proposals(
    admin: &app::models::User,
    (firm_id, run_id, step_id): (i64, i64, i64),
    case_id: i64,
    contact_id: i64,
) -> laravel::Result<()> {
    for (idx, (agent, tool, arguments)) in office_proposal_specs(case_id, contact_id).into_iter().enumerate() {
        let call = ToolCall {
            id: format!("office-{idx}"),
            name: tool.to_string(),
            arguments,
        };
        let out = Box::pin(execute_tool(
            admin,
            firm_id,
            run_id,
            step_id,
            agent,
            None,
            &FakeLlmProvider,
            "fake-embedding-v1",
            &call,
        ))
        .await?;
        assert_eq!(out.outcome, "ok", "{tool}: {}", out.result);
    }
    Ok(())
}

fn office_proposal_specs(case_id: i64, contact_id: i64) -> [(SubagentType, &'static str, Value); 4] {
    let appt = json!({
        "title": "Reunião de alinhamento", "date": "2029-03-16", "start_time": "14:00",
        "legal_case_id": case_id, "contact_id": contact_id,
    });
    let inter = json!({ "contact_id": contact_id, "channel": "ligacao", "summary": "Retorno sobre documentos" });
    let hours = json!({ "legal_case_id": case_id, "minutes": 60, "description": "Revisão da peça" });
    let task = json!({ "title": "Confirmar envio da procuração", "area": "crm", "priority": "high" });
    [
        (SubagentType::Agenda, "propose_appointment", appt),
        (SubagentType::Atendimento, "propose_interaction", inter),
        (SubagentType::Agenda, "propose_time_entry", hours),
        (SubagentType::Agenda, "propose_case_task", task),
    ]
}
