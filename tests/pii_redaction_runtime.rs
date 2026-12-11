//! PII redaction gate on the agent runtime (#213, ADR 0075): orchestrator, subtask, synthesiser, tool results,
//! tool-call arguments, a resumed run, and what ends up persisted.

use std::sync::Arc;

use app::models::{AgentMessageRecord, AgentProposal, AgentRun, AgentSession, LegalCase, User};
use app::services::agent_runtime::{RuntimeBudgets, execute_run_with_budgets};
use app::services::agents::{LlmProvider, ToolCall};
use app::services::pii_redaction::factory;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

#[path = "common/pii_support.rs"]
mod pii_support;
use pii_support::{CNJ, CPF, Capture, EMAIL, completion, seeded_firm_and_admin, sentence};

const CASE_CPF: &str = "083.016.613-05";

fn app_with_gemini() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

fn wrapped(capture: &Arc<Capture>) -> Arc<dyn LlmProvider> {
    factory::wrap(Arc::clone(capture) as Arc<dyn LlmProvider>)
}

fn call(id: &str, name: &str, arguments: serde_json::Value) -> ToolCall {
    ToolCall {
        id: id.to_string(),
        name: name.to_string(),
        arguments,
    }
}

fn with_calls(
    mut done: app::services::agents::AgentCompletion,
    calls: Vec<ToolCall>,
) -> app::services::agents::AgentCompletion {
    done.tool_calls = calls;
    done
}

async fn session_for(user: &User, case: &LegalCase) -> laravel::Result<AgentSession> {
    create!(AgentSession {
        firm_id: case.firm_id,
        user_id: user.id,
        legal_case_id: Some(case.id),
        title_encrypted: "Sessão PII".to_string(),
    })
    .await
}

/// A queued run; with a stored plan it is an already approved (resumed) run.
async fn queued_run(user: &User, case: &LegalCase, prompt: &str, plan: Option<String>) -> laravel::Result<AgentRun> {
    let session = session_for(user, case).await?;
    let approved = plan.as_ref().map(|_| laravel::now().timestamp());
    create!(AgentRun {
        firm_id: case.firm_id,
        session_id: session.id,
        user_id: user.id,
        legal_case_id: Some(case.id),
        status: "queued".to_string(),
        prompt_encrypted: prompt.to_string(),
        plan_json_encrypted: plan,
        plan_revision: 1,
        plan_approved_by_id: approved.map(|_| user.id),
        plan_approved_at: approved,
        token_budget: 20_000,
        tokens_used: 0,
    })
    .await
}

async fn messages_of(run: &AgentRun) -> laravel::Result<Vec<String>> {
    let rows = AgentMessageRecord::query()
        .filter(AgentMessageRecord::run_id.eq(run.id))
        .get()
        .await?;
    Ok(rows
        .iter()
        .map(|row| row.content_encrypted.as_str().to_string())
        .collect())
}

async fn execute(capture: &Arc<Capture>, user: &User, run: AgentRun) -> laravel::Result<AgentRun> {
    let provider = wrapped(capture);
    Box::pin(execute_run_with_budgets(
        provider.as_ref(),
        user,
        run,
        RuntimeBudgets::default(),
    ))
    .await
}

/// A fresh run (orchestrator, one tool step, subtask answer, synthesiser) over a case whose title holds a CPF.
async fn fresh_run(app: &Application) -> laravel::Result<(Arc<Capture>, AgentRun)> {
    let (firm, admin) = seeded_firm_and_admin(app).await?;
    let title = format!("Caso do cliente CPF {CASE_CPF}");
    let case = create!(LegalCase::factory() { firm_id: firm.id, title: title }).await?;
    let plan = json!({"subtasks": [{"agent_type": "processo", "objective": "Analisar [CNJ_1] do cliente [CPF_1]"}]});
    let summary = call("c1", "get_case_summary", json!({"legal_case_id": case.id}));
    let id = case.id;
    let capture = Arc::new(Capture::scripted([
        completion(&plan.to_string()),
        with_calls(completion(""), vec![summary]),
        completion(&format!("Processo lido [processo:{id}]")),
        completion(&format!("Sobre [CNJ_1] e [CPF_1] ([CPF_9] inventado) [processo:{id}]")),
    ]));
    let run = queued_run(&admin, &case, &sentence(), None).await?;
    let finished = execute(&capture, &admin, run).await?;
    Ok((capture, finished))
}

#[laravel::test(app = app_with_gemini)]
async fn every_runtime_call_sees_placeholders_and_redacted_tool_results(app: Application) -> laravel::Result<()> {
    let (capture, finished) = fresh_run(&app).await?;
    assert_eq!(finished.status, "completed");
    let calls = capture.requests().len();
    assert_eq!(calls, 4, "orchestrator, tool step, subtask answer, synthesiser");
    capture.assert_clean();
    let sent = capture.everything_sent();
    assert!(sent.contains("[CPF_1]") && sent.contains("[CNJ_1]"));
    assert!(!sent.contains(CASE_CPF), "the tool result must come back redacted");
    assert!(
        sent.contains("[CPF_2]"),
        "the case title CPF is the second distinct CPF"
    );
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn answer_and_plan_are_persisted_with_real_values(app: Application) -> laravel::Result<()> {
    let (_, finished) = fresh_run(&app).await?;
    let answer = finished.answer_encrypted.as_ref().unwrap().as_str().to_string();
    assert!(
        answer.contains(CNJ) && answer.contains(CPF) && answer.contains("[CPF_9]"),
        "{answer}"
    );
    let plan = finished.plan_json_encrypted.as_ref().unwrap().as_str().to_string();
    assert!(
        plan.contains(CNJ) && plan.contains(CPF) && !plan.contains("[CNJ_"),
        "{plan}"
    );
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn agent_messages_never_hold_a_placeholder(app: Application) -> laravel::Result<()> {
    let (_, finished) = fresh_run(&app).await?;
    for message in messages_of(&finished).await? {
        assert!(
            !message.contains("[CPF_1]") && !message.contains("[CNJ_1]"),
            "a placeholder was persisted"
        );
    }
    Ok(())
}

/// An approved run whose stored plan holds real values; the model proposes a task using placeholders.
async fn resumed_run(app: &Application) -> laravel::Result<(Arc<Capture>, AgentRun)> {
    let (firm, admin) = seeded_firm_and_admin(app).await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, title: "Caso retomado".to_string() }).await?;
    let stored = json!([{"agent_type": "processo", "objective": format!("Contatar {EMAIL} sobre CPF {CPF}")}]);
    let arguments = json!({"legal_case_id": case.id, "title": "Contatar [EMAIL_1] sobre [CPF_1]", "priority": "high"});
    let id = case.id;
    let capture = Arc::new(Capture::scripted([
        with_calls(completion(""), vec![call("p1", "propose_case_task", arguments)]),
        completion(&format!("Proposta registrada [processo:{id}]")),
        completion(&format!("Concluído [processo:{id}]")),
    ]));
    let run = queued_run(&admin, &case, &sentence(), Some(stored.to_string())).await?;
    let finished = execute(&capture, &admin, run).await?;
    Ok((capture, finished))
}

#[laravel::test(app = app_with_gemini)]
async fn resumed_run_rebuilds_the_same_numbering(app: Application) -> laravel::Result<()> {
    let (capture, finished) = resumed_run(&app).await?;
    assert_eq!(finished.status, "completed");
    let calls = capture.requests().len();
    assert_eq!(calls, 3, "the orchestrator call is skipped after approval");
    capture.assert_clean();
    let first = serde_json::to_string(&capture.requests()[0].turns).unwrap();
    assert!(
        first.contains("[EMAIL_1]") && first.contains("[CPF_1]"),
        "numbering rebuilt from stored real text"
    );
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn the_tool_runs_with_restored_arguments(app: Application) -> laravel::Result<()> {
    let (_, finished) = resumed_run(&app).await?;
    let proposals = AgentProposal::query()
        .filter(AgentProposal::run_id.eq(finished.id))
        .get()
        .await?;
    assert_eq!(proposals.len(), 1);
    let title = proposals[0].title_encrypted.as_str().to_string();
    assert!(
        title.contains(EMAIL) && title.contains(CPF),
        "the tool ran with real values: {title}"
    );
    Ok(())
}
