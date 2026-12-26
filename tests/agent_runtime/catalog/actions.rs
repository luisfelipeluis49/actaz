//! The actions the assistant may propose (#393): what the person reads before approving, and what is refused at once.

use super::{
    Desk, SEALED_TEXTS, WEDNESDAY, approve, assert_not_disclosed, case_and_client, records, sealed_case,
    setup_firm_and_admin, valid_actions,
};
use crate::common::encrypted::text;
use crate::common::members::{LAWYER_EMAIL, add_member, member_with_permissions, seeded_user};
use crate::common::parse::instant;
use app::models::{AgentProposal, Firm};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn payload(proposal: &AgentProposal) -> Value {
    serde_json::from_str(text(&proposal.payload_encrypted)).expect("a JSON payload")
}

#[laravel::test]
async fn an_appointment_shows_day_times_contact_and_case(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (case, client) = case_and_client(firm.id).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let [(tool, arguments), ..] = valid_actions(case.id, client.id);
    let proposal = desk.propose(tool, arguments).await?;
    assert_eq!(
        (proposal.kind.as_str(), proposal.agent_type.as_str()),
        ("create_appointment", "agenda")
    );
    assert_eq!(proposal.legal_case_id, Some(case.id));
    assert_eq!(
        text(&proposal.title_encrypted),
        "Agendar compromisso: Reunião com a cliente (sexta-feira, 16/03/2029, das 14:00 às 15:00) — contato: Marina \
         Prado — processo: Ação de despejo"
    );
    let expected = json!({
        "title": "Reunião com a cliente",
        "area": "law",
        "date": "2029-03-16",
        "start_time": "14:00",
        "end_time": "15:00",
        "location": "Sala 2",
        "description": "Levar a procuração",
        "legal_case_id": case.id,
        "contact_id": client.id,
        "contact_name": "Marina Prado",
    });
    assert_eq!(payload(&proposal), expected);

    // About a contact only, it belongs to the CRM agenda; an explicit area wins.
    let visit = json!({ "title": "Visita", "date": "2029-03-16", "start_time": "9:30", "contact_id": client.id });
    assert_eq!(payload(&desk.propose(tool, visit).await?)["area"], "crm");
    let office = json!({ "title": "Mudança", "date": "2029-03-16", "start_time": "08:00", "area": "adm" });
    assert_eq!(payload(&desk.propose(tool, office).await?)["area"], "adm");
    Ok(())
}

#[laravel::test]
async fn an_interaction_shows_who_when_and_which_way(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (case, client) = case_and_client(firm.id).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let [_, (tool, arguments), ..] = valid_actions(case.id, client.id);
    let proposal = desk.propose(tool, arguments).await?;
    assert_eq!(
        (proposal.kind.as_str(), proposal.agent_type.as_str()),
        ("register_interaction", "atendimento")
    );
    assert_eq!(
        text(&proposal.title_encrypted),
        "Registrar no histórico de Marina Prado: ligação (do escritório para o contato), quarta-feira, 14/03/2029 às \
         12:00"
    );
    let expected = json!({
        "contact_id": client.id,
        "contact_name": "Marina Prado",
        "channel": "ligacao",
        "direction": "saida",
        "occurred_at": "2029-03-14T12:00",
        "summary": "Confirmou o envio dos documentos",
    });
    assert_eq!(payload(&proposal), expected);
    Ok(())
}

#[laravel::test]
async fn an_interaction_may_have_a_direction_a_day_and_a_time(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (_, client) = case_and_client(firm.id).await?;
    let desk = Desk::open(&firm, &admin).await?;
    let tool = "propose_interaction";

    let base = json!({ "contact_id": client.id, "channel": "nota", "summary": "Prefere contato à tarde" });
    let with = |extra: Value| {
        let mut arguments = base.clone();
        arguments
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        arguments
    };
    let note = payload(&desk.propose(tool, base.clone()).await?);
    assert_eq!(note["direction"], "interna");
    let yesterday = payload(&desk.propose(tool, with(json!({ "date": "2029-03-13" }))).await?);
    assert_eq!(yesterday["occurred_at"], "2029-03-13T12:00");
    let received = with(json!({ "channel": "email", "direction": "entrada", "date": "2029-03-13", "time": "08:15" }));
    let received = payload(&desk.propose(tool, received).await?);
    assert_eq!(
        (&received["direction"], &received["occurred_at"]),
        (&json!("entrada"), &json!("2029-03-13T08:15"))
    );
    Ok(())
}

#[laravel::test]
async fn hours_and_reminders_show_their_facts(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (case, client) = case_and_client(firm.id).await?;
    let desk = Desk::open(&firm, &admin).await?;
    let [_, _, (hours, hours_arguments), (task, task_arguments)] = valid_actions(case.id, client.id);

    let proposal = desk.propose(hours, hours_arguments).await?;
    assert_eq!(proposal.kind, "log_time_entry");
    assert_eq!(proposal.legal_case_id, Some(case.id));
    assert_eq!(
        text(&proposal.title_encrypted),
        "Lançar 1:30 h (faturável) em quarta-feira, 14/03/2029: Preparação da audiência — processo: Ação de despejo"
    );
    let expected = json!({
        "legal_case_id": case.id,
        "worked_on": "2029-03-14",
        "minutes": 90,
        "description": "Preparação da audiência",
        "billable": true,
    });
    assert_eq!(payload(&proposal), expected);

    let proposal = desk.propose(task, task_arguments).await?;
    assert_eq!((proposal.kind.as_str(), proposal.legal_case_id), ("create_task", None));
    assert_eq!(
        text(&proposal.title_encrypted),
        "Criar tarefa: Ligar para a Marina (para quinta-feira, 15/03/2029)"
    );
    assert_eq!(payload(&proposal)["area"], "law");
    assert_eq!(records(firm.id).await?, [0; 4], "nothing exists before the approval");
    Ok(())
}

/// Arguments the module behind each action would refuse. The model hears why and nothing is proposed.
fn invalid_calls(case_id: i64, contact_id: i64) -> Vec<(&'static str, Value)> {
    let day = "2029-03-16";
    let long = |length: usize| "a".repeat(length);
    let mut calls: Vec<(&'static str, Value)> = Vec::new();
    calls.extend(
        [
            json!({ "date": day, "start_time": "14:00" }),
            json!({ "title": long(256), "date": day, "start_time": "14:00" }),
            json!({ "title": "Reunião", "start_time": "14:00" }),
            json!({ "title": "Reunião", "date": day }),
            json!({ "title": "Reunião", "date": "sexta", "start_time": "14:00" }),
            json!({ "title": "Reunião", "date": day, "start_time": "25:00" }),
            json!({ "title": "Reunião", "date": day, "start_time": "14:00", "end_time": "13:00" }),
            json!({ "title": "Reunião", "date": day, "start_time": "14:00", "end_time": "14:00" }),
            json!({ "title": "Reunião", "date": day, "start_time": "14:00", "location": long(501) }),
            json!({ "title": "Reunião", "date": day, "start_time": "14:00", "description": long(5001) }),
            json!({ "title": "Reunião", "date": day, "start_time": "14:00", "area": "rh" }),
        ]
        .map(|arguments| ("propose_appointment", arguments)),
    );
    calls.extend(
        [
            json!({ "channel": "ligacao", "summary": "Ligou" }),
            json!({ "contact_id": contact_id, "summary": "Ligou" }),
            json!({ "contact_id": contact_id, "channel": "telegrama", "summary": "Ligou" }),
            json!({ "contact_id": contact_id, "channel": "ligacao" }),
            json!({ "contact_id": contact_id, "channel": "ligacao", "summary": long(2001) }),
            json!({ "contact_id": contact_id, "channel": "ligacao", "summary": "Ligou", "direction": "volta" }),
            json!({ "contact_id": contact_id, "channel": "ligacao", "summary": "Ligou", "date": "ontem" }),
            json!({ "contact_id": contact_id, "channel": "ligacao", "summary": "Ligou", "time": "8h" }),
        ]
        .map(|arguments| ("propose_interaction", arguments)),
    );
    calls.extend(invalid_hours_and_tasks(case_id, &long));
    calls
}

fn invalid_hours_and_tasks(case_id: i64, long: &dyn Fn(usize) -> String) -> Vec<(&'static str, Value)> {
    let hours = [
        json!({ "minutes": 30, "description": "Pesquisa" }),
        json!({ "legal_case_id": case_id, "description": "Pesquisa" }),
        json!({ "legal_case_id": case_id, "minutes": 0, "description": "Pesquisa" }),
        json!({ "legal_case_id": case_id, "minutes": 1441, "description": "Pesquisa" }),
        json!({ "legal_case_id": case_id, "minutes": 30 }),
        json!({ "legal_case_id": case_id, "minutes": 30, "description": long(501) }),
        json!({ "legal_case_id": case_id, "minutes": 30, "description": "Pesquisa", "date": "hoje" }),
    ];
    let tasks = [
        json!({}),
        json!({ "title": "  " }),
        json!({ "title": "Ligar", "due_on": "amanhã" }),
        json!({ "title": "Ligar", "area": "rh" }),
    ];
    let hours = hours.map(|arguments| ("propose_time_entry", arguments));
    let tasks = tasks.map(|arguments| ("propose_case_task", arguments));
    hours.into_iter().chain(tasks).collect()
}

/// The results a model reads name their sources as `[kind:id]`; copied into a record, that is noise.
#[laravel::test]
async fn citation_tokens_stay_out_of_what_a_proposal_records(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (case, client) = case_and_client(firm.id).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let reminder = json!({
        "title": format!("Ligar para a Marina [contato:{}] sobre a réplica", client.id),
        "description": format!("[processo:{}] Levar o [anexo 2] e o prazo [prazo:3].", case.id),
    });
    let task = payload(&desk.propose("propose_case_task", reminder).await?);
    assert_eq!(task["title"], "Ligar para a Marina sobre a réplica");
    assert_eq!(task["description"], "Levar o [anexo 2] e o prazo.");

    let interaction = json!({
        "contact_id": client.id,
        "channel": "ligacao",
        "summary": format!("Confirmou [[processo:{}]] o envio ([contato:{}]) do [anexo [prazo:4]", case.id, client.id),
    });
    let logged = payload(&desk.propose("propose_interaction", interaction).await?);
    assert_eq!(logged["summary"], "Confirmou o envio do [anexo");

    let hours = json!({ "legal_case_id": case.id, "minutes": 90, "description": "Réplica [processo:1][prazo:2]" });
    assert_eq!(
        payload(&desk.propose("propose_time_entry", hours).await?)["description"],
        "Réplica"
    );
    Ok(())
}

#[laravel::test]
async fn what_the_module_would_refuse_is_never_proposed(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (case, client) = case_and_client(firm.id).await?;
    let desk = Desk::open(&firm, &admin).await?;
    for (tool, arguments) in invalid_calls(case.id, client.id) {
        let output = desk.expect("error", tool, arguments).await?;
        let reason = output.result["error"].as_str().unwrap_or_default();
        assert!(!reason.is_empty(), "{tool} must say what is wrong");
    }
    assert_eq!(desk.proposal_count().await?, 0);
    Ok(())
}

/// AGENTS.md §5.3: nothing is proposed for a sealed case. Cases and contacts of others look like missing ones.
#[laravel::test]
async fn sealed_foreign_and_erased_records_take_no_proposal(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let sealed = sealed_case(firm.id).await?;
    let other_firm = create!(Firm::factory() {}).await?;
    let (foreign_case, foreign_contact) = case_and_client(other_firm.id).await?;
    let (case, mut client) = case_and_client(firm.id).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let [appointment, interaction, hours, _] = valid_actions(sealed.id, client.id);
    let task = (
        "propose_case_task",
        json!({ "title": "Juntar cópia", "legal_case_id": sealed.id }),
    );
    for (tool, arguments) in [appointment, hours, task] {
        let output = desk.expect("sealed_placeholder", tool, arguments).await?;
        assert!(output.citations.is_empty());
        assert_not_disclosed(&output, &SEALED_TEXTS);
    }
    let [appointment, _, hours, _] = valid_actions(foreign_case.id, client.id);
    for (tool, arguments) in [appointment, hours] {
        desk.expect("not_found", tool, arguments).await?;
    }
    let [appointment, foreign_interaction, ..] = valid_actions(case.id, foreign_contact.id);
    for (tool, arguments) in [appointment, foreign_interaction] {
        desk.expect("not_found", tool, arguments).await?;
    }
    update!(client {
        anonymized_at: Some(laravel::now().timestamp())
    })
    .await?;
    let (tool, arguments) = interaction;
    desk.expect("not_found", tool, arguments).await?;
    assert_eq!(desk.proposal_count().await?, 0);
    Ok(())
}

/// A case may be sealed while a run about it goes on. From then on not even what names no case is proposed.
#[laravel::test]
async fn a_run_about_a_sealed_case_proposes_nothing(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let sealed = sealed_case(firm.id).await?;
    let (case, client) = case_and_client(firm.id).await?;
    let desk = Desk::about(&firm, &admin, Some(sealed.id)).await?;
    let [_, interaction, _, reminder] = valid_actions(case.id, client.id);
    let meeting = json!({ "title": "Reunião", "date": "2029-03-16", "start_time": "14:00" });
    for (tool, arguments) in [interaction, reminder, ("propose_appointment", meeting)] {
        desk.expect("sealed_placeholder", tool, arguments).await?;
    }
    assert_eq!(desk.proposal_count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn each_action_asks_for_its_modules_permission(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, _, _) = setup_firm_and_admin().await?;
    let (case, client) = case_and_client(firm.id).await?;
    let reader = member_with_permissions(&firm, &["agentes.usar", "law.cases.view", "crm.contacts.view"]).await?;
    let desk = Desk::open(&firm, &reader).await?;
    for (tool, arguments) in valid_actions(case.id, client.id) {
        desk.expect("denied", tool, arguments).await?;
    }
    assert_eq!(desk.proposal_count().await?, 0);
    Ok(())
}

/// The CRM's own rules: who may not do legal triage records administrative entries only, and a supervised lawyer only
/// on an opportunity they assist, which the assistant can't choose.
#[laravel::test]
async fn the_crm_rules_for_restricted_members_apply(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, _, _) = setup_firm_and_admin().await?;
    let (_, client) = case_and_client(firm.id).await?;
    let call = json!({ "contact_id": client.id, "channel": "ligacao", "summary": "Contou o caso" });

    let assistant = seeded_user("colaborador@gammarogoncalves.com.br").await?;
    let desk = Desk::open(&firm, &assistant).await?;
    let output = desk.expect("error", "propose_interaction", call.clone()).await?;
    assert_eq!(output.result["error"], "Registre apenas interações administrativas.");
    let papers = json!({ "contact_id": client.id, "channel": "documentos", "summary": "Entregou a procuração" });
    desk.propose("propose_interaction", papers).await?;

    let supervised = seeded_user("supervisionado@gammarogoncalves.com.br").await?;
    let desk = Desk::open(&firm, &supervised).await?;
    desk.expect("error", "propose_interaction", call).await?;
    assert_eq!(desk.proposal_count().await?, 0);
    Ok(())
}

/// A person may belong to two firms: the action follows the firm of the conversation, not the first one.
#[laravel::test]
async fn the_conversations_firm_decides(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (_, _, admin_profile) = setup_firm_and_admin().await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    let second = create!(Firm::factory() {}).await?;
    add_member(&second, &lawyer, admin_profile.id).await?;
    let (case, client) = case_and_client(second.id).await?;
    let desk = Desk::open(&second, &lawyer).await?;
    for (tool, arguments) in valid_actions(case.id, client.id) {
        let proposal = desk.propose(tool, arguments).await?;
        approve(&lawyer, &proposal).await?;
    }
    assert_eq!(records(second.id).await?, [1; 4]);
    Ok(())
}
