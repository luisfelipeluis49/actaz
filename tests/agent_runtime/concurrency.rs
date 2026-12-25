use super::{ScriptedProvider, app_with_gemini, completion, disable_auto_run, enable_erp_ai, setup_firm_and_admin};
use app::jobs::RunAgentSession;
use app::models::{AgentProposal, AgentRun, AgentSession, AgentSubtask, Firm, LegalCase, User};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::ToolCall;
use laravel::model::create;
use laravel::queue::dispatch;
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

fn duplicate_job_provider(case_id: i64) -> Arc<ScriptedProvider> {
    Arc::new(ScriptedProvider::new([
        completion(
            &json!({ "subtasks": [{ "agent_type": "processo", "objective": "Propor tarefa" }] }).to_string(),
            vec![],
            20,
            "dup-orch",
        ),
        completion(
            "",
            vec![ToolCall {
                id: "dup-tc".to_string(),
                name: "propose_case_task".to_string(),
                arguments: json!({ "legal_case_id": case_id, "title": "Tarefa única" }),
            }],
            20,
            "dup-sub-1",
        ),
        completion("Proposta criada [sem fonte vinculada]", vec![], 20, "dup-sub-2"),
        completion("Concluído [sem fonte vinculada]", vec![], 20, "dup-synth"),
    ]))
}

/// The run holds exactly one subtask and one proposal.
async fn assert_single_subtask_and_proposal(run_id: i64) -> laravel::Result<()> {
    assert_eq!(
        AgentSubtask::query()
            .filter(AgentSubtask::run_id.eq(run_id))
            .count()
            .await?,
        1
    );
    assert_eq!(
        AgentProposal::query()
            .filter(AgentProposal::run_id.eq(run_id))
            .count()
            .await?,
        1
    );
    Ok(())
}

/// Creating a session pauses the run at plan approval.
async fn start_plan_run(
    app: &Application,
    firm: &Firm,
    admin: &User,
    case_id: i64,
) -> laravel::Result<(AgentSession, AgentRun)> {
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Propor tarefa única", "legal_case_id": case_id }))
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .acting_as(admin)
        .await
        .assert_redirect();

    let session = AgentSession::query()
        .filter(AgentSession::firm_id.eq(firm.id) & AgentSession::user_id.eq(admin.id))
        .order_by(AgentSession::id.desc())
        .first()
        .await?
        .unwrap();
    let run = AgentRun::query()
        .filter(AgentRun::session_id.eq(session.id))
        .first()
        .await?
        .unwrap();
    Ok((session, run))
}

async fn approve_plan(app: &Application, admin: &User, session: &AgentSession, run: &AgentRun) {
    app.post(format!(
        "/erp/juridico/agentes/{}/runs/{}/plan/aprovar",
        session.id, run.id
    ))
    .json(json!({ "plan_revision": 1 }))
    .header("x-inertia", "true")
    .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
    .acting_as(admin)
    .await
    .assert_redirect();
}

#[laravel::test(app = app_with_gemini)]
async fn duplicate_job_after_plan_approval_executes_once(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    disable_auto_run(&mut firm).await?;

    let open_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Job Duplicado".to_string(),
    })
    .await?;
    let provider = duplicate_job_provider(open_case.id);
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    let (session, run) = start_plan_run(&app, &firm, &admin, open_case.id).await?;

    approve_plan(&app, &admin, &session, &run).await;

    let calls_after_first = provider.requests().len();
    assert_single_subtask_and_proposal(run.id).await?;

    // Re-dispatching the same job must be a no-op (atomic claim sees status != 'queued').
    Box::pin(
        dispatch(RunAgentSession {
            firm_id: firm.id,
            user_id: admin.id,
            run_id: run.id,
        })
        .into_future(),
    )
    .await?;

    assert_eq!(provider.requests().len(), calls_after_first);
    assert_single_subtask_and_proposal(run.id).await
}

/// Where a recorded proposal belongs.
#[derive(Clone, Copy)]
struct ProposalTarget {
    firm_id: i64,
    session_id: i64,
    run_id: i64,
    subtask_id: i64,
}

async fn seed_running_target(firm_id: i64, admin_id: i64) -> laravel::Result<ProposalTarget> {
    let session = create!(AgentSession {
        firm_id: firm_id,
        user_id: admin_id,
        legal_case_id: None::<i64>,
        title_encrypted: "Concorrência".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: session.id,
        user_id: admin_id,
        legal_case_id: None::<i64>,
        status: "running".to_string(),
        prompt_encrypted: "Propor".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let subtask = create!(AgentSubtask {
        firm_id: firm_id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "running".to_string(),
        objective_encrypted: "Propor".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;
    Ok(ProposalTarget {
        firm_id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: subtask.id,
    })
}

async fn record_memory_proposal(target: ProposalTarget, title: &str, payload: &str) -> laravel::Result<AgentProposal> {
    app::services::agent_runtime::proposals::record_proposal(
        target.firm_id,
        target.session_id,
        target.run_id,
        target.subtask_id,
        None,
        "processo",
        "propose_memory",
        title,
        payload,
    )
    .await
}

/// 12 concurrent distinct proposals (with 1 already present) must stop at MAX_PROPOSALS_PER_RUN (10).
async fn record_twelve_concurrently(target: ProposalTarget) -> (usize, usize) {
    let mut handles = Vec::with_capacity(12);
    for i in 0..12 {
        let payload = format!(r#"{{"title":"Prop {i}","content":"Corpo {i}","scope":"firm","legal_case_id":null}}"#);
        let title = format!("Prop {i}");
        handles.push(laravel::task::spawn(async move {
            record_memory_proposal(target, &title, &payload).await
        }));
    }
    let mut ok_count = 0;
    let mut err_count = 0;
    for handle in handles {
        match handle.await.unwrap() {
            Ok(_) => ok_count += 1,
            Err(_) => err_count += 1,
        }
    }
    (ok_count, err_count)
}

#[laravel::test]
async fn concurrent_record_proposal_dedupes_and_enforces_cap(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let target = seed_running_target(firm.id, admin.id).await?;

    // Two concurrent identical proposals must both return Ok with the exact same proposal id.
    let same_payload = r#"{"title":"Mesma proposta","content":"Corpo","scope":"firm","legal_case_id":null}"#;
    let (r1, r2) = tokio::join!(
        record_memory_proposal(target, "Mesma proposta", same_payload),
        record_memory_proposal(target, "Mesma proposta", same_payload)
    );
    let p1 = r1?;
    let p2 = r2?;
    assert_eq!(p1.id, p2.id);

    let (ok_count, err_count) = record_twelve_concurrently(target).await;
    assert_eq!(ok_count, 9);
    assert_eq!(err_count, 3);

    let total_rows = AgentProposal::query()
        .filter(AgentProposal::firm_id.eq(firm.id) & AgentProposal::run_id.eq(target.run_id))
        .count()
        .await?;
    assert_eq!(total_rows, 10);

    Ok(())
}
