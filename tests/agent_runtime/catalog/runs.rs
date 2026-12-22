//! Whole runs of the new agents (#393) with a scripted model: from the approved plan to the record.

use super::super::{ScriptedProvider, app_with_gemini, completion, disable_auto_run, enable_erp_ai, system_prompt};
use super::{WEDNESDAY, approve, case_and_client, records, setup_firm_and_admin};
use crate::common::parse::instant;
use app::models::{AgentProposal, AgentRun, AgentSession, AgentSubtask, AgentToolCall, Appointment, Firm, User};
use app::services::agent_runtime::{RuntimeBudgets, execute_run_with_budgets};
use app::services::agents::{CompletionRequest, ToolCall};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// A run whose one-step plan the user approved, or that started by itself as read-only.
async fn planned_run(firm: &Firm, user: &User, agent: &str, automatic: bool, budget: i64) -> laravel::Result<AgentRun> {
    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: user.id,
        title_encrypted: "Conversa de teste".to_string(),
    })
    .await?;
    let plan = json!([{ "agent_type": agent, "objective": "Marcar reunião com Marina Prado na sexta às 14h" }]);
    create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: user.id,
        status: "queued".to_string(),
        prompt_encrypted: "Marque uma reunião com a Marina na sexta às 14h".to_string(),
        plan_json_encrypted: Some(plan.to_string()),
        plan_revision: 1,
        plan_approved_by_id: Some(user.id),
        plan_approved_at: Some(laravel::now().timestamp()),
        plan_auto_approved: automatic,
        token_budget: budget,
        tokens_used: 0,
    })
    .await
}

fn tool_call(name: &str, arguments: Value) -> ToolCall {
    ToolCall {
        id: format!("call-{name}"),
        name: name.to_string(),
        arguments,
    }
}

async fn finish(provider: &ScriptedProvider, user: &User, run: AgentRun) -> laravel::Result<AgentRun> {
    Box::pin(execute_run_with_budgets(provider, user, run, RuntimeBudgets::default())).await
}

fn offered(request: &CompletionRequest) -> Vec<&str> {
    request.tools.iter().map(|tool| tool.name.as_str()).collect()
}

/// The model searches the person, proposes the appointment and answers.
fn appointment_script(contact_id: i64) -> ScriptedProvider {
    let search = tool_call("buscar_contatos", json!({ "query": "Marina Prado" }));
    let appointment = tool_call(
        "propose_appointment",
        json!({ "title": "Reunião", "date": "2029-03-16", "start_time": "14:00", "contact_id": contact_id }),
    );
    let answer = format!("Preparei a proposta de reunião para aprovação [contato:{contact_id}].");
    ScriptedProvider::new([
        completion("", vec![search], 10, "r-1"),
        completion("", vec![appointment], 10, "r-2"),
        completion(&answer, vec![], 10, "r-3"),
        completion(&answer, vec![], 10, "r-4"),
    ])
}

#[laravel::test(app = app_with_gemini)]
async fn a_request_becomes_an_appointment_after_the_approval(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    disable_auto_run(&mut firm).await?;
    let (_, client) = case_and_client(firm.id).await?;
    let provider = appointment_script(client.id);
    let run = planned_run(&firm, &admin, "agenda", false, 10_000).await?;
    let run = finish(&provider, &admin, run).await?;
    assert_eq!(run.status, "completed");

    let requests = provider.requests();
    assert!(system_prompt(&requests[0]).contains("sexta-feira = 2029-03-16"));
    assert!(offered(&requests[0]).contains(&"propose_appointment"));
    let step = AgentSubtask::query()
        .filter(AgentSubtask::run_id.eq(run.id))
        .first_or_fail()
        .await?;
    assert_eq!((step.agent_type.as_str(), step.status.as_str()), ("agenda", "done"));
    let answer = run.answer_encrypted.as_deref().expect("an answer");
    assert!(
        answer.contains(&format!("[contato:{}]", client.id)),
        "the source stays: {answer}"
    );

    assert_eq!(records(firm.id).await?, [0; 4], "the run itself creates nothing");
    let proposal = AgentProposal::query()
        .filter(AgentProposal::run_id.eq(run.id))
        .first_or_fail()
        .await?;
    assert_eq!(
        (proposal.kind.as_str(), proposal.agent_type.as_str()),
        ("create_appointment", "agenda")
    );
    let (_, appointment_id) = approve(&admin, &proposal).await?;
    let appointment = Appointment::find_or_fail(appointment_id).await?;
    assert_eq!(appointment.starts_at, instant("2029-03-16T17:00:00Z"));
    Ok(())
}

/// A run that started by itself only reads: its agents get no action, and one the model calls anyway is refused.
#[laravel::test(app = app_with_gemini)]
async fn an_automatic_run_proposes_nothing(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let (_, client) = case_and_client(firm.id).await?;
    for agent in ["agenda", "atendimento"] {
        let provider = appointment_script(client.id);
        let run = planned_run(&firm, &admin, agent, true, 10_000).await?;
        let run = finish(&provider, &admin, run).await?;
        let requests = provider.requests();
        assert!(offered(&requests[0]).contains(&"buscar_contatos"), "{agent}");
        assert!(
            !offered(&requests[0]).iter().any(|name| name.starts_with("propose_")),
            "{agent}"
        );
        let refused = AgentToolCall::query()
            .filter(AgentToolCall::run_id.eq(run.id) & AgentToolCall::tool_name.eq("propose_appointment"))
            .first_or_fail()
            .await?;
        assert_eq!(refused.outcome, "denied");
    }
    assert_eq!(
        AgentProposal::query()
            .filter(AgentProposal::firm_id.eq(firm.id))
            .count()
            .await?,
        0
    );
    Ok(())
}

/// The provider's default length cuts a document draft in the middle. A step that may write one gets more room, within
/// what is left of the run's budget; the other steps keep the default.
#[laravel::test(app = app_with_gemini)]
async fn a_step_that_may_draft_gets_room_to_write(_: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    for (agent, automatic, budget, room) in [
        ("documentos", false, 100_000, Some(4096)),
        ("processo", false, 100_000, Some(4096)),
        ("documentos", false, 2_000, Some(2_000)),
        ("documentos", false, 500, Some(1024)),
        // Nothing to draft: another agent, or a run that only reads.
        ("agenda", false, 100_000, None),
        ("documentos", true, 100_000, None),
    ] {
        let provider = ScriptedProvider::new([completion("Pronto [sem fonte vinculada]", vec![], 10, "d-1")]);
        let run = planned_run(&firm, &admin, agent, automatic, budget).await?;
        finish(&provider, &admin, run).await?;
        let options = &provider.requests()[0].options;
        assert_eq!(options.max_output_tokens, room, "{agent} with {budget} tokens");
    }
    Ok(())
}
