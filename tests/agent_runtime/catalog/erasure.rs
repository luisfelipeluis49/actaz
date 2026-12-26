//! Erasing or merging a contact reaches the runs that read it or proposed something about it (#393, LGPD art. 18).

use super::{Desk, case_and_client, refusal, setup_firm_and_admin};
use crate::common::encrypted::{plain, text};
use app::models::{AgentProposal, AgentRun, AgentToolCall, Contact, User};
use app::services::{contact_merge, crm_retention, lgpd_requests};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

const ANSWER: &str = "Encontrei Beatriz Moura no CRM";

async fn lead(firm_id: i64, name: &str) -> laravel::Result<Contact> {
    create!(Contact::factory() {
        firm_id: firm_id,
        name: name.to_string(),
    })
    .await
}

/// The run read the contact with a search and wrote an answer about it.
async fn read_by_name(desk: &mut Desk<'_>, name: &str) -> laravel::Result<()> {
    let output = desk.expect("ok", "buscar_contatos", json!({ "query": name })).await?;
    assert_eq!(output.result["found"], 1);
    let run = &mut desk.run;
    update!(run {
        answer_encrypted: Some(ANSWER.to_string())
    })
    .await?;
    Ok(())
}

/// Nothing the run read or wrote is left; `placeholder` stands in for its request.
async fn assert_scrubbed(run_id: i64, placeholder: &str) -> laravel::Result<()> {
    let run = AgentRun::find_or_fail(run_id).await?;
    assert_eq!(text(&run.prompt_encrypted), placeholder);
    assert!(run.answer_encrypted.is_none());
    let calls = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(run_id))
        .get()
        .await?;
    assert!(!calls.is_empty());
    assert!(calls.iter().all(|call| call.result_encrypted.is_none()));
    Ok(())
}

async fn erase(firm_id: i64, contact: &Contact, admin: &User) -> laravel::Result<()> {
    assert!(crm_retention::request_erasure(firm_id, contact.id, admin.id).await?);
    assert!(Contact::find(contact.id).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn erasing_a_contact_scrubs_the_runs_that_read_it(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let contact = lead(firm.id, "Beatriz Moura").await?;
    let other = lead(firm.id, "Otávio Lins").await?;
    let mut reading = Desk::open(&firm, &admin).await?;
    read_by_name(&mut reading, "Beatriz").await?;
    let mut unrelated = Desk::open(&firm, &admin).await?;
    read_by_name(&mut unrelated, "Otávio").await?;
    let proposing = Desk::open(&firm, &admin).await?;
    let call = json!({ "contact_id": contact.id, "channel": "ligacao", "summary": "Pediu orçamento" });
    let proposal = proposing.propose("propose_interaction", call).await?;
    let visit = json!({ "title": "Visita", "date": "2029-03-16", "start_time": "10:00", "contact_id": contact.id });
    let visit = proposing.propose("propose_appointment", visit).await?;

    erase(firm.id, &contact, &admin).await?;

    assert_scrubbed(reading.run.id, "[eliminado]").await?;
    assert_scrubbed(proposing.run.id, "[eliminado]").await?;
    for proposal in [proposal, visit] {
        let scrubbed = AgentProposal::find_or_fail(proposal.id).await?;
        assert_eq!(text(&scrubbed.title_encrypted), "[eliminado]");
        assert_eq!(text(&scrubbed.payload_encrypted), "[eliminado]");
        assert_eq!(refusal(&admin, firm.id, proposal.id).await, 422, "{}", proposal.kind);
    }
    let kept = AgentRun::find_or_fail(unrelated.run.id).await?;
    assert_eq!(plain(&kept.answer_encrypted).map(String::as_str), Some(ANSWER));
    assert!(Contact::find(other.id).await?.is_some());
    Ok(())
}

/// After a merge the kept contact stands for both, so erasing it reaches the runs that read either.
#[laravel::test]
async fn a_merge_carries_the_runs_to_the_kept_contact(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let duplicate = lead(firm.id, "Beatriz M.").await?;
    let kept = lead(firm.id, "Beatriz Moura").await?;
    let mut desk = Desk::open(&firm, &admin).await?;
    read_by_name(&mut desk, "Beatriz M.").await?;

    Box::pin(contact_merge::merge(&admin, firm.id, duplicate.id, kept.id)).await?;
    let untouched = AgentRun::find_or_fail(desk.run.id).await?;
    assert_eq!(plain(&untouched.answer_encrypted).map(String::as_str), Some(ANSWER));

    erase(firm.id, &kept, &admin).await?;
    assert_scrubbed(desk.run.id, "[eliminado]").await
}

/// A client with an open case can't be erased, only anonymized. What the assistant read about them goes too.
#[laravel::test]
async fn an_lgpd_anonymization_scrubs_the_runs_that_read_the_client(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (_, client) = case_and_client(firm.id).await?;
    let desk = Desk::open(&firm, &admin).await?;
    // The client's name comes with the case.
    let output = desk
        .expect("ok", "buscar_processos", json!({ "query": "despejo" }))
        .await?;
    assert_eq!(output.result["cases"][0]["client"]["name"], "Marina Prado");

    let request = lgpd_requests::create_portal_request(firm.id, client.id, "eliminacao").await?;
    app.post(format!("/adm/lgpd/{}/decisao-eliminacao", request.id))
        .acting_as(&admin)
        .form([
            ("expected_revision", request.revision.to_string()),
            ("status", "atendida".to_string()),
            ("reason", "Processo em andamento".to_string()),
        ])
        .await
        .assert_redirect();
    assert_scrubbed(desk.run.id, "[removido]").await
}
