use super::{
    ScriptedProvider, case_tool_call, completion, enable_erp_ai, has_tool_result, queued_run, setup_firm_and_admin,
    system_prompt,
};
use app::models::{AgentRun, AgentSession, AgentSubtask, AgentToolCall, LegalCase, User};
use app::services::agent_runtime::{RuntimeBudgets, StoredCitations, execute_run_with_budgets};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

struct SemaphoreProbeProvider {
    plan_json: String,
    case_id: i64,
    active: AtomicUsize,
    max_active: AtomicUsize,
}

impl SemaphoreProbeProvider {
    fn new(plan_json: String, case_id: i64) -> Self {
        Self {
            plan_json,
            case_id,
            active: AtomicUsize::new(0),
            max_active: AtomicUsize::new(0),
        }
    }

    /// Records how many subagent calls are in flight at once.
    async fn track_concurrency(&self) {
        let cur = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_active.fetch_max(cur, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(30)).await;
        self.active.fetch_sub(1, Ordering::SeqCst);
    }

    async fn reply(&self, sys: &str, has_tool: bool) -> Result<AgentCompletion, LlmError> {
        if sys.contains("orquestrador") {
            return completion(&self.plan_json, vec![], 10, "o1");
        }
        if sys.contains("agente especializado") {
            self.track_concurrency().await;
            if sys.contains("especializado em Processos") && !has_tool {
                let call = case_tool_call("c-12", "get_case_summary", self.case_id);
                return completion("", vec![call], 10, "sub-tool");
            }
            return completion("ok", vec![], 10, "sub-done");
        }
        // Synthesiser mentions `processo:1` (unbracketed substring) without `[processo:12]`
        // and includes `[sem fonte vinculada]`, so citations must be empty and `has_uncited_claims` true.
        completion(
            &format!(
                "Referência parcial processo:{} [sem fonte vinculada]",
                self.case_id / 10
            ),
            vec![],
            10,
            "synth",
        )
    }
}

impl LlmProvider for SemaphoreProbeProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        Box::pin(self.reply(system_prompt(request), has_tool_result(request)))
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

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

/// Its deadline agent never answers, everything else does at once.
struct HangingStepProvider {
    plan_json: String,
}

impl LlmProvider for HangingStepProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        let sys = system_prompt(request);
        if sys.contains("especializado em Prazos") {
            return Box::pin(std::future::pending());
        }
        let is_plan = sys.contains("orquestrador");
        let text = if is_plan {
            &self.plan_json
        } else {
            "Resumo [sem fonte vinculada]"
        };
        Box::pin(async move { completion(text, vec![], 10, "quick") })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

fn four_subtask_plan() -> String {
    json!({
        "subtasks": [
            { "agent_type": "processo", "objective": "S1" },
            { "agent_type": "prazos", "objective": "S2" },
            { "agent_type": "financeiro", "objective": "S3" },
            { "agent_type": "documentos", "objective": "S4" }
        ]
    })
    .to_string()
}

/// Semaphore cap = 2 with 4 subtasks: max_active must reach 2 and never exceed 2.
async fn assert_semaphore_cap(admin: &User, session: &AgentSession, case_id: i64) -> laravel::Result<()> {
    let run_sem = queued_run(session, admin.id, case_id, ("4 subtarefas", 100_000)).await?;
    let sem_provider = SemaphoreProbeProvider::new(four_subtask_plan(), case_id);
    let finished_sem = execute_run_with_budgets(
        &sem_provider,
        admin,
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
    Ok(())
}

/// Run time budget expiry marks run `failed` with `time_budget_exceeded`.
async fn assert_time_budget_expiry(admin: &User, session: &AgentSession, case_id: i64) -> laravel::Result<()> {
    let run_slow = queued_run(session, admin.id, case_id, ("Lento", 100_000)).await?;
    let finished_slow = execute_run_with_budgets(
        &SlowProvider,
        admin,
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
async fn semaphore_cap_time_budget_and_exact_citations_work(_: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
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

    assert_semaphore_cap(&admin, &session, case_12.id).await?;
    assert_time_budget_expiry(&admin, &session, case_12.id).await
}

/// A run of two seconds with these agents, of which `prazos` hangs.
async fn run_with_a_hanging_step(admin: &User, session: &AgentSession, agents: &[&str]) -> laravel::Result<AgentRun> {
    let steps: Vec<_> = agents
        .iter()
        .map(|agent| json!({ "agent_type": agent, "objective": "Consultar" }))
        .collect();
    let provider = HangingStepProvider {
        plan_json: json!({ "subtasks": steps }).to_string(),
    };
    let run = queued_run(
        session,
        admin.id,
        session.legal_case_id.unwrap_or_default(),
        ("Trava", 100_000),
    )
    .await?;
    let budgets = RuntimeBudgets {
        run_timeout: Duration::from_secs(2),
        ..Default::default()
    };
    execute_run_with_budgets(&provider, admin, run, budgets).await
}

/// The steps end at three quarters of the run's time, the rest belongs to the final answer (#404).
#[laravel::test]
async fn a_step_that_hangs_leaves_time_for_the_final_answer(_: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Demorado".to_string(),
    })
    .await?;
    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(case.id),
        title_encrypted: "Demora".to_string(),
    })
    .await?;

    let partial = run_with_a_hanging_step(&admin, &session, &["processo", "prazos"]).await?;
    assert_eq!(partial.status, "partial");
    assert!(partial.answer_encrypted.is_some());

    let failed = run_with_a_hanging_step(&admin, &session, &["prazos"]).await?;
    assert_eq!(failed.status, "failed");
    assert_eq!(failed.error_code.as_deref(), Some("timeout"));
    Ok(())
}

fn fabricated_citation_provider(case_id: i64) -> ScriptedProvider {
    ScriptedProvider::new([
        completion(
            &json!({ "subtasks": [{ "agent_type": "processo", "objective": "Ler processo" }] }).to_string(),
            vec![],
            20,
            "fab-orch",
        ),
        completion(
            "",
            vec![case_tool_call("fab-call-1", "get_case_summary", case_id)],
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
    ])
}

fn assert_only_real_citation_kept(finished: &AgentRun, case_id: i64) {
    let stored: StoredCitations =
        serde_json::from_str(finished.citations_json_encrypted.as_ref().unwrap().as_str()).unwrap();
    assert_eq!(stored.citations.len(), 1);
    assert_eq!(stored.citations[0].ref_key, format!("processo:{case_id}"));
    assert_eq!(stored.fabricated_citations, vec!["prazo:999999".to_string()]);
}

#[laravel::test]
async fn fabricated_citations_are_flagged_in_run_and_audit(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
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
    let run = queued_run(&session, admin.id, open_case.id, ("Resuma o processo", 20_000)).await?;

    let case_id = open_case.id;
    let provider = fabricated_citation_provider(case_id);
    let finished = execute_run_with_budgets(&provider, &admin, run, RuntimeBudgets::default()).await?;
    assert_eq!(finished.status, "completed");

    assert_only_real_citation_kept(&finished, case_id);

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

/// A completed run stored before cited refs were recorded: citations exist, tool calls carry no refs.
async fn seed_legacy_run(
    firm_id: i64,
    user_id: i64,
    case_row: &LegalCase,
) -> laravel::Result<(AgentSession, AgentRun)> {
    let session = create!(AgentSession {
        firm_id: firm_id,
        user_id: user_id,
        legal_case_id: Some(case_row.id),
        title_encrypted: "Sessão pré-000510".to_string(),
    })
    .await?;
    let ref_key = format!("processo:{}", case_row.id);
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: session.id,
        user_id: user_id,
        legal_case_id: Some(case_row.id),
        status: "completed".to_string(),
        prompt_encrypted: "Resuma o processo".to_string(),
        answer_encrypted: Some(format!("Resumo conforme [{ref_key}].")),
        citations_json_encrypted: Some(legacy_citations(case_row.id).to_string()),
        token_budget: 10_000,
        tokens_used: 40,
    })
    .await?;
    seed_untagged_tool_call(firm_id, run.id, case_row.id).await?;
    Ok((session, run))
}

async fn seed_untagged_tool_call(firm_id: i64, run_id: i64, case_id: i64) -> laravel::Result<()> {
    let subtask = create!(AgentSubtask {
        firm_id: firm_id,
        run_id: run_id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Ler caso".to_string(),
        steps_used: 1,
        tokens_used: 20,
    })
    .await?;
    create!(AgentToolCall {
        firm_id: firm_id,
        run_id: run_id,
        subtask_id: subtask.id,
        tool_name: "get_case_summary".to_string(),
        argument_ids_json: json!({ "legal_case_id": case_id }).to_string(),
        cited_refs_json: None,
        outcome: "ok".to_string(),
        result_encrypted: Some("{}".to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(())
}

fn legacy_citations(case_id: i64) -> serde_json::Value {
    json!({
        "citations": [{
            "ref_key": format!("processo:{case_id}"),
            "kind": "processo",
            "id": case_id,
            "label": format!("Processo #{case_id}: Processo Legado"),
            "href": format!("/erp/juridico/cases/{case_id}"),
        }],
        "has_uncited_claims": false
    })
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
    let (session, run) = seed_legacy_run(firm.id, admin.id, &case_row).await?;
    let ref_key = format!("processo:{}", case_row.id);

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
