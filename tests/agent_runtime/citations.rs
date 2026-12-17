use super::{ScriptedProvider, completion, enable_erp_ai_for_firm, setup_firm_and_admin};
use app::models::{AgentRun, AgentSession, AgentSubtask, AgentToolCall, LegalCase};
use app::services::agent_runtime::{RuntimeBudgets, StoredCitations, execute_run_with_budgets};
use app::services::agents::{
    AgentCompletion, AgentTurn, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider,
    MessageRole, ToolCall,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[laravel::test]
async fn semaphore_cap_time_budget_and_exact_citations_work(_: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;
    let case_12 = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Doze".to_string(),
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(case_12.id),
        title_encrypted: "Concorrência".to_string(),
    })
    .await?;

    // 1. Semaphore cap = 2 with 4 subtasks: max_active must reach 2 and never exceed 2.
    let run_sem = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: Some(case_12.id),
        status: "queued".to_string(),
        prompt_encrypted: "4 subtarefas".to_string(),
        token_budget: 100_000,
        tokens_used: 0,
    })
    .await?;

    let plan_4 = json!({
        "subtasks": [
            { "agent_type": "processo", "objective": "S1" },
            { "agent_type": "prazos", "objective": "S2" },
            { "agent_type": "financeiro", "objective": "S3" },
            { "agent_type": "documentos", "objective": "S4" }
        ]
    })
    .to_string();

    struct SemaphoreProbeProvider {
        plan_json: String,
        case_id: i64,
        active: AtomicUsize,
        max_active: AtomicUsize,
    }
    impl LlmProvider for SemaphoreProbeProvider {
        fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
            let sys = request
                .turns
                .iter()
                .find_map(|t| match t {
                    AgentTurn::Message(m) if m.role == MessageRole::System => Some(m.content.as_str()),
                    _ => None,
                })
                .unwrap_or("");
            let has_tool = request.turns.iter().any(|t| matches!(t, AgentTurn::ToolResult { .. }));
            let is_subagent = sys.contains("agente especializado");
            let is_processo = sys.contains("especializado em Processos");
            let plan_json = self.plan_json.clone();
            let case_id = self.case_id;

            Box::pin(async move {
                if sys.contains("orquestrador") {
                    return completion(&plan_json, vec![], 10, "o1");
                }
                if is_subagent {
                    let cur = self.active.fetch_add(1, Ordering::SeqCst) + 1;
                    self.max_active.fetch_max(cur, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    self.active.fetch_sub(1, Ordering::SeqCst);
                    if is_processo && !has_tool {
                        return completion(
                            "",
                            vec![ToolCall {
                                id: "c-12".to_string(),
                                name: "get_case_summary".to_string(),
                                arguments: json!({ "legal_case_id": case_id }),
                            }],
                            10,
                            "sub-tool",
                        );
                    }
                    return completion("ok", vec![], 10, "sub-done");
                }
                // Synthesiser mentions `processo:1` (unbracketed substring) without `[processo:12]`
                // and includes `[sem fonte vinculada]`, so citations must be empty and `has_uncited_claims` true.
                completion(
                    &format!("Referência parcial processo:{} [sem fonte vinculada]", case_id / 10),
                    vec![],
                    10,
                    "synth",
                )
            })
        }
        fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
            Box::pin(async { Err(LlmError::NotConfigured) })
        }
    }

    let sem_provider = SemaphoreProbeProvider {
        plan_json: plan_4.clone(),
        case_id: case_12.id,
        active: AtomicUsize::new(0),
        max_active: AtomicUsize::new(0),
    };
    let finished_sem = execute_run_with_budgets(
        &sem_provider,
        &admin,
        run_sem,
        RuntimeBudgets {
            max_concurrent_subtasks: 2,
            ..Default::default()
        },
    )
    .await?;
    assert_eq!(finished_sem.status, "completed");
    let peak = sem_provider.max_active.load(Ordering::SeqCst);
    assert_eq!(peak, 2, "semaphore cap must bound concurrency to 2 (got {peak})");

    let stored_citations: StoredCitations =
        serde_json::from_str(finished_sem.citations_json_encrypted.as_ref().unwrap().as_str()).unwrap();
    assert!(
        stored_citations.citations.is_empty(),
        "unbracketed substring must not match [processo:ID]"
    );
    assert!(stored_citations.has_uncited_claims);

    // 2. Run time budget expiry marks run `failed` with `time_budget_exceeded`.
    struct SlowProvider;
    impl LlmProvider for SlowProvider {
        fn complete<'a>(&'a self, _request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
            Box::pin(async {
                tokio::time::sleep(Duration::from_millis(80)).await;
                completion("tarde", vec![], 10, "slow")
            })
        }
        fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
            Box::pin(async { Err(LlmError::NotConfigured) })
        }
    }
    let run_slow = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: Some(case_12.id),
        status: "queued".to_string(),
        prompt_encrypted: "Lento".to_string(),
        token_budget: 100_000,
        tokens_used: 0,
    })
    .await?;
    let finished_slow = execute_run_with_budgets(
        &SlowProvider,
        &admin,
        run_slow,
        RuntimeBudgets {
            run_timeout: Duration::from_millis(20),
            ..Default::default()
        },
    )
    .await?;
    assert_eq!(finished_slow.status, "failed");
    assert_eq!(finished_slow.error_code.as_deref(), Some("time_budget_exceeded"));

    Ok(())
}

#[laravel::test]
async fn fabricated_citations_are_flagged_in_run_and_audit(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;
    let open_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Processo Real",
        responsible_user_id: Some(admin.id),
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(open_case.id),
        title_encrypted: "Teste citação fabricada".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: Some(open_case.id),
        status: "queued".to_string(),
        prompt_encrypted: "Resuma o processo".to_string(),
        token_budget: 20_000,
        tokens_used: 0,
    })
    .await?;

    let case_id = open_case.id;
    let provider = ScriptedProvider::new([
        completion(
            &json!({ "subtasks": [{ "agent_type": "processo", "objective": "Ler processo" }] }).to_string(),
            vec![],
            20,
            "fab-orch",
        ),
        completion(
            "",
            vec![ToolCall {
                id: "fab-call-1".to_string(),
                name: "get_case_summary".to_string(),
                arguments: json!({ "legal_case_id": case_id }),
            }],
            20,
            "fab-sub-1",
        ),
        completion(&format!("Processo [processo:{case_id}] lido."), vec![], 20, "fab-sub-2"),
        completion(
            &format!("Conforme [processo:{case_id}] e também [prazo:999999]."),
            vec![],
            30,
            "fab-synth",
        ),
    ]);

    let finished = execute_run_with_budgets(&provider, &admin, run, RuntimeBudgets::default()).await?;
    assert_eq!(finished.status, "completed");

    let stored: StoredCitations =
        serde_json::from_str(finished.citations_json_encrypted.as_ref().unwrap().as_str()).unwrap();
    assert_eq!(stored.citations.len(), 1);
    assert_eq!(stored.citations[0].ref_key, format!("processo:{case_id}"));
    assert_eq!(stored.fabricated_citations, vec!["prazo:999999".to_string()]);

    let json_url = format!(
        "/erp/juridico/agentes/{}/runs/{}/auditoria.json",
        session.id, finished.id
    );
    let export = app.get(&json_url).acting_as(&admin).await;
    export.assert_status(200);
    let body = export.text().to_owned();
    assert!(body.contains("prazo:999999"));
    assert!(body.contains(&format!("processo:{case_id}")));

    Ok(())
}

#[laravel::test]
async fn legacy_runs_without_cited_refs_keep_stored_citations_and_skip_fabricated_check(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case_row = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Processo Legado",
        responsible_user_id: Some(admin.id),
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(case_row.id),
        title_encrypted: "Sessão pré-000510".to_string(),
    })
    .await?;
    let ref_key = format!("processo:{}", case_row.id);
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: Some(case_row.id),
        status: "completed".to_string(),
        prompt_encrypted: "Resuma o processo".to_string(),
        answer_encrypted: Some(format!("Resumo conforme [{ref_key}].")),
        citations_json_encrypted: Some(
            json!({
                "citations": [{
                    "ref_key": ref_key,
                    "kind": "processo",
                    "id": case_row.id,
                    "label": format!("Processo #{}: Processo Legado", case_row.id),
                    "href": format!("/erp/juridico/cases/{}", case_row.id),
                }],
                "has_uncited_claims": false
            })
            .to_string(),
        ),
        token_budget: 10_000,
        tokens_used: 40,
    })
    .await?;
    let subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Ler caso".to_string(),
        steps_used: 1,
        tokens_used: 20,
    })
    .await?;
    create!(AgentToolCall {
        firm_id: firm.id,
        run_id: run.id,
        subtask_id: subtask.id,
        tool_name: "get_case_summary".to_string(),
        argument_ids_json: json!({ "legal_case_id": case_row.id }).to_string(),
        cited_refs_json: None,
        outcome: "ok".to_string(),
        result_encrypted: Some("{}".to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;

    let audit_res = app
        .get(format!("/erp/juridico/agentes/{}/auditoria", session.id))
        .acting_as(&admin)
        .await;
    audit_res.assert_status(200);
    let audit_body = audit_res.text().to_owned();
    assert!(audit_body.contains("\"citation_verification_unavailable\":true"));
    assert!(audit_body.contains(&ref_key));

    let json_res = app
        .get(format!(
            "/erp/juridico/agentes/{}/runs/{}/auditoria.json",
            session.id, run.id
        ))
        .acting_as(&admin)
        .await;
    json_res.assert_status(200);
    let json_val: serde_json::Value = serde_json::from_str(&json_res.text()).expect("valid json");
    assert_eq!(json_val["citation_verification_unavailable"], true);
    assert_eq!(json_val["fabricated_citations"], json!([]));
    assert_eq!(json_val["citation_refs"], json!([ref_key]));

    Ok(())
}
