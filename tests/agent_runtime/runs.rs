use super::{ScriptedProvider, app_with_gemini, completion, enable_erp_ai_for_firm, setup_firm_and_admin};
use app::jobs::RunAgentSession;
use app::models::deadline::{NewDeadline, create_deadline_for_case_by};
use app::models::{AgentMessageRecord, AgentRun, AgentSession, AgentSubtask, AgentToolCall, LegalCase};
use app::services::agent_runtime::{RuntimeBudgets, RuntimeLlmOverride, execute_run_with_budgets};
use app::services::agents::{
    AgentCompletion, AgentTurn, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider,
    MessageRole, ToolCall,
};
use app::services::vault::{NewDocument, store_bytes};
use app::support::deadlines::{CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind};
use laravel::db;
use laravel::model::create;
use laravel::queue::dispatch;
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Barrier;

#[laravel::test(app = app_with_gemini)]
async fn parallel_subagents_execute_and_cite_sources_with_append_only_audit(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

    let legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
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
            request: DeadlineRequest {
                kind: DeadlineKind::Procedural,
                trigger_kind: TriggerKind::Publication,
                trigger_date: civil::date(2026, 12, 1),
                length: 15,
                unit: LengthUnit::BusinessDays,
                doubled_reason: None,
                substantive_nature: None,
                court: CourtRef::default(),
                soft_offset_days: 2,
                alternate_trigger: None,
            },
        },
    ))
    .await?;

    // Upload a Vault document linked to the case.
    Box::pin(store_bytes(
        firm.id,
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

    // Barrier of 2 proves `processo` and `prazos` subagents run concurrently (would deadlock if sequential).
    let barrier = Arc::new(Barrier::new(2));
    let plan_json = json!({
        "subtasks": [
            { "agent_type": "processo", "objective": "Ler dados do processo" },
            { "agent_type": "prazos", "objective": "Ler prazos determinísticos" }
        ]
    })
    .to_string();

    struct ParallelBarrierProvider {
        plan_json: String,
        case_id: i64,
        deadline_id: i64,
        barrier: Arc<Barrier>,
    }
    impl LlmProvider for ParallelBarrierProvider {
        fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
            let sys = request
                .turns
                .iter()
                .find_map(|t| match t {
                    AgentTurn::Message(m) if m.role == MessageRole::System => Some(m.content.as_str()),
                    _ => None,
                })
                .unwrap_or("");
            let has_tool_result = request.turns.iter().any(|t| matches!(t, AgentTurn::ToolResult { .. }));
            let is_processo = sys.contains("especializado em Processos");
            let is_prazos = sys.contains("especializado em Prazos");
            let barrier = self.barrier.clone();
            let plan_json = self.plan_json.clone();
            let case_id = self.case_id;
            let deadline_id = self.deadline_id;

            Box::pin(async move {
                if (is_processo || is_prazos) && !has_tool_result {
                    barrier.wait().await;
                }
                if sys.contains("orquestrador") {
                    completion(&plan_json, vec![], 50, "req-orch")
                } else if is_processo && !has_tool_result {
                    completion(
                        "",
                        vec![ToolCall {
                            id: "c1".to_string(),
                            name: "get_case_summary".to_string(),
                            arguments: json!({ "legal_case_id": case_id }),
                        }],
                        40,
                        "req-sub-1a",
                    )
                } else if is_prazos && !has_tool_result {
                    completion(
                        "",
                        vec![ToolCall {
                            id: "c2".to_string(),
                            name: "list_case_deadlines".to_string(),
                            arguments: json!({ "legal_case_id": case_id }),
                        }],
                        40,
                        "req-sub-2a",
                    )
                } else if is_processo {
                    completion(
                        &format!("Processo ativo [processo:{case_id}]"),
                        vec![],
                        30,
                        "req-sub-1b",
                    )
                } else if is_prazos {
                    completion(
                        &format!("Prazo fatal encontrado [prazo:{deadline_id}]"),
                        vec![],
                        30,
                        "req-sub-2b",
                    )
                } else {
                    completion(
                        &format!(
                            "O processo Ação de Cobrança Alfa [processo:{case_id}] possui o prazo Contestação [prazo:{deadline_id}]."
                        ),
                        vec![],
                        60,
                        "req-synth",
                    )
                }
            })
        }
        fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
            Box::pin(async { Err(LlmError::NotConfigured) })
        }
    }

    let scripted = Arc::new(ParallelBarrierProvider {
        plan_json,
        case_id: legal_case.id,
        deadline_id: deadline.id,
        barrier,
    });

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

    let run = AgentRun::query()
        .filter(AgentRun::session_id.eq(session.id))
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
            .contains(&format!("[processo:{}]", legal_case.id))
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

    // Show page renders citations, encrypt_history, and no-store.
    let show = Box::pin(
        app.get(format!("/erp/juridico/agentes/{}", session.id))
            .acting_as(&admin)
            .into_future(),
    )
    .await;
    show.assert_ok().assert_header("cache-control", "private, no-store");
    let page = show.assert_inertia();
    assert!(page.page().encrypt_history);
    let citations = page.page().props["runs"][0]["citations"].as_array().unwrap();
    assert_eq!(citations.len(), 2);

    // Key rotation command succeeds.
    Box::pin(app.command("sealed:rotate-keys").into_future())
        .await
        .assert_successful();

    Ok(())
}

#[laravel::test]
async fn step_limit_token_budget_and_partial_failure_behave_deterministically(_: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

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

    // 1. Partial failure: one subtask fails (step limit), sibling succeeds -> run.status = "partial".
    let run_partial = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: Some(legal_case.id),
        status: "queued".to_string(),
        prompt_encrypted: "Teste parcial".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;

    let plan_json = json!({
        "subtasks": [
            { "agent_type": "processo", "objective": "Vai estourar passos" },
            { "agent_type": "prazos", "objective": "Vai concluir" }
        ]
    })
    .to_string();

    let loop_tool = ToolCall {
        id: "loop".to_string(),
        name: "get_case_summary".to_string(),
        arguments: json!({ "legal_case_id": legal_case.id }),
    };

    struct RoleRoutedProvider {
        plan_json: String,
        loop_tool: ToolCall,
    }
    impl LlmProvider for RoleRoutedProvider {
        fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
            let sys = request
                .turns
                .iter()
                .find_map(|t| match t {
                    AgentTurn::Message(m) if m.role == MessageRole::System => Some(m.content.as_str()),
                    _ => None,
                })
                .unwrap_or("");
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

    let provider_partial = RoleRoutedProvider {
        plan_json: plan_json.clone(),
        loop_tool,
    };

    let finished = execute_run_with_budgets(
        &provider_partial,
        &admin,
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

    // 2. Token budget exceeded stops the run cleanly.
    let run_budget = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: Some(legal_case.id),
        status: "queued".to_string(),
        prompt_encrypted: "Teste orçamento tokens".to_string(),
        token_budget: 15,
        tokens_used: 0,
    })
    .await?;

    let provider_budget = ScriptedProvider::new([
        completion(&plan_json, vec![], 20, "b1"), // uses 20 > budget 15
    ]);
    let finished_budget = execute_run_with_budgets(
        &provider_budget,
        &admin,
        run_budget,
        RuntimeBudgets {
            token_budget: 15,
            ..Default::default()
        },
    )
    .await?;
    assert_eq!(finished_budget.status, "failed");

    let _ = AgentMessageRecord::query().count().await?;
    Ok(())
}

fn app_with_paid_services_false() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "false")
        .create()
}

#[laravel::test(app = app_with_paid_services_false)]
async fn paid_services_false_or_disabled_job_fails_closed_without_provider_calls(
    app: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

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

    // If a queued run reaches RunAgentSession while the gate is off, it marks failed (`ai_disabled`) + finished_at.
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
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
