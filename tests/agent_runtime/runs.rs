use super::{
    ScriptedProvider, app_with_gemini, case_tool_call, completion, enable_erp_ai, has_tool_result,
    procedural_deadline_request, setup_firm_and_admin, system_prompt,
};
use app::jobs::RunAgentSession;
use app::models::deadline::{NewDeadline, create_deadline_for_case_by};
use app::models::{AgentMessageRecord, AgentRun, AgentSession, AgentSubtask, AgentToolCall, Firm, LegalCase, User};
use app::services::agent_runtime::{RuntimeBudgets, RuntimeLlmOverride, execute_run_with_budgets};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, ToolCall,
};
use app::services::vault::{NewDocument, store_bytes};
use laravel::db;
use laravel::model::create;
use laravel::queue::dispatch;
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Barrier;

struct ParallelBarrierProvider {
    plan_json: String,
    case_id: i64,
    deadline_id: i64,
    barrier: Arc<Barrier>,
}

impl ParallelBarrierProvider {
    fn reply(&self, sys: &str, has_tool_result: bool) -> Result<AgentCompletion, LlmError> {
        let (case_id, deadline_id) = (self.case_id, self.deadline_id);
        if sys.contains("orquestrador") {
            return completion(&self.plan_json, vec![], 50, "req-orch");
        }
        let is_processo = sys.contains("especializado em Processos");
        let is_prazos = sys.contains("especializado em Prazos");
        match (is_processo, is_prazos, has_tool_result) {
            (true, _, false) => {
                let call = case_tool_call("c1", "get_case_summary", case_id);
                completion("", vec![call], 40, "req-sub-1a")
            }
            (_, true, false) => {
                let call = case_tool_call("c2", "list_case_deadlines", case_id);
                completion("", vec![call], 40, "req-sub-2a")
            }
            (true, _, true) => completion(
                &format!("Processo ativo [processo:{case_id}]"),
                vec![],
                30,
                "req-sub-1b",
            ),
            (_, true, true) => completion(
                &format!("Prazo fatal encontrado [prazo:{deadline_id}]"),
                vec![],
                30,
                "req-sub-2b",
            ),
            _ => completion(
                &format!(
                    "O processo Ação de Cobrança Alfa [processo:{case_id}] possui o prazo Contestação [prazo:{deadline_id}]."
                ),
                vec![],
                60,
                "req-synth",
            ),
        }
    }
}

impl LlmProvider for ParallelBarrierProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        let sys = system_prompt(request);
        let has_tool_result = has_tool_result(request);
        let is_specialist = sys.contains("especializado em Processos") || sys.contains("especializado em Prazos");
        let barrier = self.barrier.clone();
        let res = self.reply(sys, has_tool_result);

        Box::pin(async move {
            if is_specialist && !has_tool_result {
                barrier.wait().await;
            }
            res
        })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

/// A case with a deadline and a Vault document linked to it.
async fn seed_case_with_deadline_and_document(firm_id: i64, admin: &User) -> laravel::Result<(LegalCase, i64)> {
    let legal_case = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Ação de Cobrança Alfa".to_string(),
        case_number: Some("0000001-23.2026.8.26.0100".to_string()),
    })
    .await?;

    let deadline = Box::pin(create_deadline_for_case_by(
        &legal_case,
        Some(admin.id),
        NewDeadline {
            title: "Contestação".to_string(),
            assignee_id: Some(admin.id),
            request: procedural_deadline_request(),
        },
    ))
    .await?;

    // Upload a Vault document linked to the case.
    Box::pin(store_bytes(
        firm_id,
        NewDocument {
            title: "Contrato Social",
            kind: "contract",
            legal_case_id: Some(legal_case.id),
            contact_id: None,
            uploaded_by_id: Some(admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4\n%test\n".to_vec(),
    ))
    .await?;
    Ok((legal_case, deadline.id))
}

async fn assert_parallel_run_completed(session_id: i64, case_id: i64) -> laravel::Result<AgentRun> {
    let run = AgentRun::query()
        .filter(AgentRun::session_id.eq(session_id))
        .first()
        .await?
        .expect("run created");
    assert_eq!(run.status, "completed");
    assert_eq!(run.tokens_used, 250);
    assert!(
        run.answer_encrypted
            .as_ref()
            .unwrap()
            .as_str()
            .contains(&format!("[processo:{case_id}]"))
    );

    let tool_calls = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(run.id))
        .get()
        .await?;
    assert_eq!(tool_calls.len(), 2);

    // Append-only trigger rejects UPDATE and DELETE on agent_tool_calls.
    let tc_id = tool_calls[0].id;
    assert!(
        db::query!("DELETE FROM agent_tool_calls WHERE id = {tc_id}")
            .statement()
            .await
            .is_err()
    );
    Ok(run)
}

/// Barrier of 2 proves `processo` and `prazos` subagents run concurrently (would deadlock if sequential).
fn parallel_provider(case_id: i64, deadline_id: i64) -> ParallelBarrierProvider {
    ParallelBarrierProvider {
        plan_json: json!({
            "subtasks": [
                { "agent_type": "processo", "objective": "Ler dados do processo" },
                { "agent_type": "prazos", "objective": "Ler prazos determinísticos" }
            ]
        })
        .to_string(),
        case_id,
        deadline_id,
        barrier: Arc::new(Barrier::new(2)),
    }
}

async fn assert_show_page_cites_sources(app: &Application, admin: &User, session_id: i64) {
    // Show page renders citations, encrypt_history, and no-store.
    let show = Box::pin(
        app.get(format!("/erp/juridico/agentes/{}", session_id))
            .acting_as(admin)
            .into_future(),
    )
    .await;
    show.assert_ok().assert_header("cache-control", "private, no-store");
    let page = show.assert_inertia();
    assert!(page.page().encrypt_history);
    let citations = page.page().props["runs"][0]["citations"].as_array().unwrap();
    assert_eq!(citations.len(), 2);
}

#[laravel::test(app = app_with_gemini)]
async fn parallel_subagents_execute_and_cite_sources_with_append_only_audit(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let (legal_case, deadline_id) = seed_case_with_deadline_and_document(firm.id, &admin).await?;

    let scripted = Arc::new(parallel_provider(legal_case.id, deadline_id));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    let res = Box::pin(
        app.post("/erp/juridico/agentes")
            .json(json!({
                "prompt": "Resuma o processo e seus prazos.",
                "legal_case_id": legal_case.id
            }))
            .acting_as(&admin)
            .into_future(),
    )
    .await;
    let session = AgentSession::query().first().await?.expect("session created");
    res.assert_redirect_to(format!("/erp/juridico/agentes/{}", session.id));
    assert_parallel_run_completed(session.id, legal_case.id).await?;

    assert_show_page_cites_sources(&app, &admin, session.id).await;

    // Key rotation command succeeds.
    Box::pin(app.command("sealed:rotate-keys").into_future())
        .await
        .assert_successful();

    Ok(())
}

struct RoleRoutedProvider {
    plan_json: String,
    loop_tool: ToolCall,
}

impl LlmProvider for RoleRoutedProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        let sys = system_prompt(request);
        let res = if sys.contains("orquestrador") {
            completion(&self.plan_json, vec![], 10, "p1")
        } else if sys.contains("especializado em Processos") {
            completion("", vec![self.loop_tool.clone()], 10, "p-proc")
        } else if sys.contains("especializado em Prazos") {
            completion("Sem prazos abertos.", vec![], 10, "p-prazo")
        } else {
            completion(
                "Prazos verificados; resumo do processo falhou [sem fonte vinculada].",
                vec![],
                10,
                "p-synth",
            )
        };
        Box::pin(async move { res })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

async fn queued_run(
    session: &AgentSession,
    user_id: i64,
    case_id: i64,
    (prompt, token_budget): (&str, i64),
) -> laravel::Result<AgentRun> {
    create!(AgentRun {
        firm_id: session.firm_id,
        session_id: session.id,
        user_id: user_id,
        legal_case_id: Some(case_id),
        status: "queued".to_string(),
        prompt_encrypted: prompt.to_string(),
        token_budget: token_budget,
        tokens_used: 0,
    })
    .await
}

/// One subtask fails (step limit), its sibling succeeds -> run.status = "partial".
async fn assert_partial_failure(
    admin: &User,
    run_partial: AgentRun,
    case_id: i64,
    plan_json: &str,
) -> laravel::Result<()> {
    let provider_partial = RoleRoutedProvider {
        plan_json: plan_json.to_string(),
        loop_tool: case_tool_call("loop", "get_case_summary", case_id),
    };
    let finished = execute_run_with_budgets(
        &provider_partial,
        admin,
        run_partial,
        RuntimeBudgets {
            max_subtasks: 4,
            max_tool_steps: 2,
            max_concurrent_subtasks: 4,
            run_timeout: Duration::from_secs(10),
            token_budget: 10_000,
        },
    )
    .await?;
    assert_eq!(finished.status, "partial");
    let subtasks = AgentSubtask::query()
        .filter(AgentSubtask::run_id.eq(finished.id))
        .get()
        .await?;
    assert!(subtasks.iter().any(|s| s.status == "failed"));
    assert!(subtasks.iter().any(|s| s.status == "done"));
    Ok(())
}

async fn assert_token_budget_fails_run(
    admin: &User,
    session: &AgentSession,
    case_id: i64,
    plan_json: &str,
) -> laravel::Result<()> {
    // Token budget exceeded stops the run cleanly.
    let run_budget = queued_run(&session, admin.id, case_id, ("Teste orçamento tokens", 15)).await?;
    let provider_budget = ScriptedProvider::new([
        completion(plan_json, vec![], 20, "b1"), // uses 20 > budget 15
    ]);
    let finished_budget = execute_run_with_budgets(
        &provider_budget,
        admin,
        run_budget,
        RuntimeBudgets {
            token_budget: 15,
            ..Default::default()
        },
    )
    .await?;
    assert_eq!(finished_budget.status, "failed");
    Ok(())
}

#[laravel::test]
async fn step_limit_token_budget_and_partial_failure_behave_deterministically(_: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;

    let legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Orçamento".to_string(),
    })
    .await?;
    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(legal_case.id),
        title_encrypted: "Teste limites".to_string(),
    })
    .await?;
    let plan_json = json!({
        "subtasks": [
            { "agent_type": "processo", "objective": "Vai estourar passos" },
            { "agent_type": "prazos", "objective": "Vai concluir" }
        ]
    })
    .to_string();

    let run_partial = queued_run(&session, admin.id, legal_case.id, ("Teste parcial", 10_000)).await?;
    assert_partial_failure(&admin, run_partial, legal_case.id, &plan_json).await?;

    assert_token_budget_fails_run(&admin, &session, legal_case.id, &plan_json).await?;

    let _ = AgentMessageRecord::query().count().await?;
    Ok(())
}

fn app_with_paid_services_false() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "false")
        .create()
}

/// If a queued run reaches RunAgentSession while the gate is off, it marks failed (`ai_disabled`) + finished_at.
async fn assert_late_job_fails_closed(
    firm: &Firm,
    admin: &User,
    session_id: i64,
    spy: &ScriptedProvider,
) -> laravel::Result<()> {
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session_id,
        user_id: admin.id,
        legal_case_id: None,
        status: "queued".to_string(),
        prompt_encrypted: "Execução tardia".to_string(),
        token_budget: 1000,
        tokens_used: 0,
    })
    .await?;
    dispatch(RunAgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        run_id: run.id,
    })
    .await?;
    let updated = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(updated.status, "failed");
    assert_eq!(updated.error_code.as_deref(), Some("ai_disabled"));
    assert!(updated.finished_at.is_some());
    assert!(spy.requests().is_empty());
    Ok(())
}

#[laravel::test(app = app_with_paid_services_false)]
async fn paid_services_false_or_disabled_job_fails_closed_without_provider_calls(
    app: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;

    let spy = Arc::new(ScriptedProvider::default());
    app.swap(RuntimeLlmOverride(Some(spy.clone())));

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "Sessão bloqueada".to_string(),
    })
    .await?;

    // POST /erp/juridico/agentes and POST /runs both refuse with 422 and zero provider calls.
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Resuma o processo" }))
        .acting_as(&admin)
        .await
        .assert_unprocessable();
    app.post(format!("/erp/juridico/agentes/{}/runs", session.id))
        .json(json!({ "prompt": "Nova pergunta" }))
        .acting_as(&admin)
        .await
        .assert_unprocessable();
    assert!(spy.requests().is_empty());

    assert_late_job_fails_closed(&firm, &admin, session.id, &spy).await?;
    Ok(())
}
