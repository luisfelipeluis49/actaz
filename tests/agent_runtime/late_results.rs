//! What the model or a tool still delivers after its run was closed or its contact erased (#393, ADR 0083).

use super::contact_context::attach_pdf;
use super::interruption::{InterruptedProvider, Meanwhile, app_with_waiting_jobs, case_session, execute};
use super::seed::{
    Links, about, one_step_plan, record_statements, seed_client_with_case, seed_contact, seed_run, seed_session,
    seed_subtask,
};
use super::{ScriptedProvider, app_with_gemini, completion, setup_firm_and_admin};
use crate::common::encrypted::text;
use app::config::filesystems::VAULT_DISK;
use app::models::{AgentMessageRecord, AgentProposal, AgentRun, AgentToolCall, Contact, LegalCase, User};
use app::services::agent_runtime::proposals::record_proposal;
use app::services::agent_runtime::{RuntimeBudgets, execute_run_with_budgets};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, ToolCall,
};
use app::services::lgpd_requests::create_portal_request;
use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::SignedDuration;
use serde_json::json;

const NAME: &str = "Helena Sigilosa Dias";

/// Records a proposal as the tool does once its arguments are checked.
async fn propose(run: &AgentRun, step_id: i64, title: &str) -> laravel::Result<AgentProposal> {
    let payload = json!({ "title": title, "content": "Conteúdo sugerido", "scope": "firm", "legal_case_id": null });
    record_proposal(
        run.firm_id,
        run.session_id,
        run.id,
        step_id,
        None,
        "processo",
        "propose_memory",
        title,
        &payload.to_string(),
    )
    .await
}

#[laravel::test(app = app_with_gemini)]
async fn a_run_closed_during_a_tool_call_takes_no_proposal(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let closings = [
        Meanwhile::UserStops,
        Meanwhile::SweepPasses(SignedDuration::from_mins(3)),
        Meanwhile::LeadIsErased,
        Meanwhile::MemberIsRevoked,
    ];
    for closing in closings {
        let lead = create!(Contact::factory() { firm_id: firm.id }).await?;
        let session = seed_session(firm.id, admin.id, about(lead.id)).await?;
        let run = seed_run(&session, "running").await?;
        let step = seed_subtask(&run, "running").await?;
        propose(&run, step.id, "Antes").await?;

        closing.happen(&run).await?;
        let refused = propose(&run, step.id, "Depois").await.expect_err("the run is closed");
        assert_eq!(refused.status(), 409, "{closing:?}");
        let recorded = AgentProposal::query().filter(AgentProposal::run_id.eq(run.id));
        assert_eq!(recorded.count().await?, 1, "{closing:?}");
    }
    Ok(())
}

/// A queued run about the case and the contact.
async fn queued_run(user: &User, case: &LegalCase, contact_id: i64) -> laravel::Result<AgentRun> {
    let links = Links {
        case_id: Some(case.id),
        contact_id: Some(contact_id),
    };
    seed_run(&seed_session(case.firm_id, user.id, links).await?, "queued").await
}

/// The messages and tool calls of the run are all there, for the numbers, and say nothing but `left`.
async fn assert_only_numbers_left(run: &AgentRun, messages: usize, left: &str) -> laravel::Result<()> {
    let stored = AgentMessageRecord::query()
        .filter(AgentMessageRecord::run_id.eq(run.id))
        .get()
        .await?;
    assert_eq!(stored.len(), messages);
    for message in &stored {
        assert_eq!(text(&message.content_encrypted), left, "{}", message.role);
        assert_eq!(message.attachments_json, None, "{}", message.role);
    }
    let tool_calls = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(run.id))
        .get()
        .await?;
    assert!(tool_calls.iter().all(|call| call.result_encrypted.is_none()));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn an_answer_that_comes_after_an_erasure_is_stored_without_its_content(_: Application) -> laravel::Result<()> {
    let (admin, case, _) = case_session().await?;
    // The plan, the step's request for a tool, its report and the synthesis.
    for during_call in 1..=4 {
        let lead = seed_contact(case.firm_id, NAME).await?;
        let run = queued_run(&admin, &case, lead.id).await?;
        let provider = InterruptedProvider::new(&run, case.id, during_call, Meanwhile::LeadIsErased);
        let (ended, calls) = execute(&provider, &admin).await?;
        assert_eq!((ended.status.as_str(), calls), ("cancelled", during_call));
        assert_only_numbers_left(&ended, during_call, "[eliminado]").await?;
    }
    Ok(())
}

/// Each erasure leaves its own text behind, and a late answer gets that one.
#[laravel::test(app = app_with_gemini)]
async fn a_late_answer_looks_like_the_rest_of_its_run(_: Application) -> laravel::Result<()> {
    let (admin, case, _) = case_session().await?;
    let client = seed_client_with_case(case.firm_id, NAME).await?;
    let request = create_portal_request(case.firm_id, client.id, "eliminacao").await?;
    let run = queued_run(&admin, &case, client.id).await?;
    let anonymized = Meanwhile::ClientIsAnonymized {
        request_id: request.id,
        revision: request.revision,
    };
    let provider = InterruptedProvider::new(&run, case.id, 3, anonymized);
    let (ended, calls) = execute(&provider, &admin).await?;
    assert_eq!((ended.status.as_str(), calls), ("cancelled", 3));
    assert_only_numbers_left(&ended, 3, "[removido]").await
}

#[laravel::test(app = app_with_waiting_jobs)]
async fn a_late_answer_does_not_list_the_erased_files(app: Application) -> laravel::Result<()> {
    let (admin, case, _) = case_session().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let lead = seed_contact(case.firm_id, NAME).await?;
    attach_pdf(&app, &admin, &[("contact_id", lead.id.to_string())]).await?;
    let run = AgentRun::query().order_by(AgentRun::id.desc()).first_or_fail().await?;
    assert_eq!((run.status.as_str(), run.contact_id), ("queued", Some(lead.id)));

    let provider = InterruptedProvider::new(&run, case.id, 1, Meanwhile::LeadIsErased);
    let (ended, _) = execute(&provider, &admin).await?;
    assert_only_numbers_left(&ended, 2, "[eliminado]").await
}

/// The document search asks the provider for an embedding, and the contact is erased before it answers.
struct ErasedDuringSearch(InterruptedProvider);

impl LlmProvider for ErasedDuringSearch {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        self.0.complete(request)
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async move {
            self.0.meanwhile.happen(&self.0.run).await.expect("erasure");
            self.0.embed(request).await
        })
    }
}

/// A plan and a step that searches the documents of the case.
fn searching(run: &AgentRun, case_id: i64) -> ErasedDuringSearch {
    let search = ToolCall {
        id: "tc-search".to_string(),
        name: "buscar_documentos".to_string(),
        arguments: json!({ "legal_case_id": case_id, "query": NAME }),
    };
    ErasedDuringSearch(InterruptedProvider {
        script: ScriptedProvider::new([
            completion(&one_step_plan(), vec![], 10, "plan"),
            completion("", vec![search], 10, "step"),
        ]),
        during_call: 0,
        run: run.clone(),
        meanwhile: Meanwhile::LeadIsErased,
    })
}

#[laravel::test(app = app_with_gemini)]
async fn a_tool_result_that_comes_after_an_erasure_is_not_stored(_: Application) -> laravel::Result<()> {
    let (admin, case, _) = case_session().await?;
    let lead = seed_contact(case.firm_id, NAME).await?;
    let run = queued_run(&admin, &case, lead.id).await?;
    let provider = searching(&run, case.id);
    let ended = Box::pin(execute_run_with_budgets(
        &provider,
        &admin,
        run,
        RuntimeBudgets::default(),
    ))
    .await?;
    assert_eq!(ended.status, "cancelled");
    assert_only_numbers_left(&ended, 2, "[eliminado]").await?;

    let call = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(ended.id))
        .first_or_fail()
        .await?;
    assert_eq!(
        (call.tool_name.as_str(), call.outcome.as_str()),
        ("buscar_documentos", "ok")
    );
    // Which case the call touched stays on record: the redaction rule asks for it.
    let touched = db::query!("SELECT legal_case_id FROM agent_tool_call_cases WHERE tool_call_id = {call.id}")
        .select_as::<i64>()
        .await?;
    assert_eq!(touched, [case.id]);
    Ok(())
}

/// A merge only moves the link: the run goes on and keeps what it says.
#[laravel::test(app = app_with_gemini)]
async fn an_answer_that_comes_after_a_merge_keeps_its_content(_: Application) -> laravel::Result<()> {
    let (admin, case, _) = case_session().await?;
    let source = seed_contact(case.firm_id, NAME).await?;
    let target = create!(Contact::factory() { firm_id: case.firm_id }).await?;
    let run = queued_run(&admin, &case, source.id).await?;
    let provider = InterruptedProvider::new(&run, case.id, 3, Meanwhile::ContactIsMergedInto(target.id));
    let (ended, calls) = execute(&provider, &admin).await?;
    assert_eq!((ended.status.as_str(), calls), ("completed", 4));
    assert_eq!(AgentRun::find_or_fail(ended.id).await?.contact_id, Some(target.id));

    let messages = AgentMessageRecord::query()
        .filter(AgentMessageRecord::run_id.eq(ended.id))
        .order_by(AgentMessageRecord::id.asc())
        .get()
        .await?;
    let said: Vec<&str> = messages.iter().map(|m| text(&m.content_encrypted)).collect();
    let (report, answer) = (
        "Resumo do processo [sem fonte vinculada]",
        "Resposta final [sem fonte vinculada]",
    );
    assert_eq!(said[2..], [report, answer]);
    Ok(())
}

/// The tests above let the erasure come first. This lock covers the other order: it makes an erasure that comes during
/// the insert wait, and then find the new row.
#[laravel::test(app = app_with_gemini)]
async fn the_run_is_held_while_a_result_is_stored(_: Application) -> laravel::Result<()> {
    let (admin, case, _) = case_session().await?;
    let lead = seed_contact(case.firm_id, NAME).await?;
    let run = queued_run(&admin, &case, lead.id).await?;
    let provider = InterruptedProvider::new(&run, case.id, 0, Meanwhile::UserStops);
    let statements = record_statements();
    execute(&provider, &admin).await?;

    let statements = statements.lock().unwrap();
    for (table, rows) in [("agent_messages", 4), ("agent_tool_calls", 1)] {
        let insert = format!("insert into \"{table}\"");
        let inserts = statements.windows(2).filter(|pair| pair[1].starts_with(&insert));
        let held = inserts.map(|pair| pair[0].contains("\"agent_runs\"") && pair[0].ends_with("for share"));
        assert_eq!(held.collect::<Vec<_>>(), vec![true; rows], "{table}");
    }
    Ok(())
}
