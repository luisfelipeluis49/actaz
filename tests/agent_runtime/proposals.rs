use super::{ScriptedProvider, app_with_gemini, completion, disable_auto_run, enable_erp_ai, setup_firm_and_admin};
use crate::common::encrypted::text;
use app::models::{
    ActivityLog, AgentProposal, AgentRun, AgentSession, AgentSubtask, AgentToolCall, Firm, FirmMemory, FirmUser,
    LegalCase, Permission, Profile, ProfilePermission, Task, User, VaultDocument,
};
use app::services::agent_runtime::tools::{ToolExecutionOutput, execute_tool};
use app::services::agent_runtime::{RuntimeBudgets, SubagentType, execute_run_with_budgets};
use app::services::agents::{FakeLlmProvider, ToolCall};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// A user holding `agentes.usar` + `law.cases.view` but WITHOUT `agenda.manage`, `law.vault.manage`, `law.memory.manage`.
pub(super) async fn limited_proposer(firm_id: i64) -> laravel::Result<User> {
    let limited_profile = create!(Profile {
        name: "Agentes Sem Escrita".to_string(),
        label_pt: "Agentes Sem Escrita".to_string(),
        description: "Pode usar agentes, sem gerenciar agenda/cofre/memória".to_string(),
    })
    .await?;
    for perm_key in ["agentes.usar", "law.cases.view"] {
        let perm = Permission::query()
            .filter(Permission::key.eq(perm_key))
            .first()
            .await?
            .unwrap();
        create!(ProfilePermission {
            profile_id: limited_profile.id,
            permission_id: perm.id,
        })
        .await?;
    }
    let limited_user = create!(User::factory() { name: "Limitado".to_string() }).await?;
    create!(FirmUser {
        firm_id: firm_id,
        user_id: limited_user.id,
        profile_id: limited_profile.id,
        active: true,
    })
    .await?;
    Ok(limited_user)
}

/// A session with one running run and one running subtask of the `processo` agent.
async fn seed_proposal_run(
    firm_id: i64,
    user: &User,
    case_id: i64,
    (session_title, prompt): (&str, &str),
) -> laravel::Result<(AgentSession, AgentRun, AgentSubtask)> {
    let session = create!(AgentSession {
        firm_id: firm_id,
        user_id: user.id,
        legal_case_id: Some(case_id),
        title_encrypted: session_title.to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: session.id,
        user_id: user.id,
        legal_case_id: Some(case_id),
        status: "running".to_string(),
        prompt_encrypted: prompt.to_string(),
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
    Ok((session, run, subtask))
}

/// Executes one `processo` tool call as `user` against the run and subtask.
async fn call_proposal_tool(
    user: &User,
    (firm_id, run_id, subtask_id): (i64, i64, i64),
    default_case_id: Option<i64>,
    call: ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    execute_tool(
        user,
        firm_id,
        run_id,
        subtask_id,
        SubagentType::Processo,
        default_case_id,
        &FakeLlmProvider,
        "gemini-embedding-001",
        &call,
    )
    .await
}

/// Every proposal tool call must be accepted (`ok`); permission is only checked on approval.
pub(super) async fn propose_all(
    user: &User,
    ids: (i64, i64, i64),
    case_id: i64,
    (id_prefix, specs): (&str, Vec<(&str, serde_json::Value)>),
) -> laravel::Result<()> {
    for (idx, (name, arguments)) in specs.into_iter().enumerate() {
        let call = ToolCall {
            id: format!("{id_prefix}-{idx}"),
            name: name.to_string(),
            arguments,
        };
        let out = call_proposal_tool(user, ids, Some(case_id), call).await?;
        assert_eq!(out.outcome, "ok");
    }
    Ok(())
}

pub(super) fn admin_proposal_specs(case_id: i64) -> Vec<(&'static str, serde_json::Value)> {
    vec![
        (
            "propose_case_task",
            json!({ "legal_case_id": case_id, "title": "Tarefa Rejeitada" }),
        ),
        (
            "propose_case_task",
            json!({ "legal_case_id": case_id, "title": "Revisar contestação", "priority": "high" }),
        ),
        (
            "propose_vault_draft",
            json!({
                "legal_case_id": case_id,
                "title": "Minuta de petição",
                "kind": "petition",
                "content": "Excelentíssimo Senhor Doutor Juiz..."
            }),
        ),
        (
            "propose_firm_memory",
            json!({
                "title": "Tese de prescrição",
                "content": "Aplicar prazo trienal do CC art. 206 §3º.",
                "scope": "firm",
                "legal_case_id": case_id
            }),
        ),
    ]
}

fn limited_proposal_specs(case_id: i64) -> Vec<(&'static str, serde_json::Value)> {
    vec![
        (
            "propose_case_task",
            json!({ "legal_case_id": case_id, "title": "Sem permissão tarefa" }),
        ),
        (
            "propose_vault_draft",
            json!({ "legal_case_id": case_id, "title": "Sem permissão cofre", "content": "Texto" }),
        ),
        (
            "propose_firm_memory",
            json!({ "title": "Sem permissão memória", "content": "Texto" }),
        ),
    ]
}

pub(super) async fn proposals_of_run(run_id: i64) -> laravel::Result<Vec<AgentProposal>> {
    AgentProposal::query()
        .filter(AgentProposal::run_id.eq(run_id))
        .order_by(AgentProposal::id.asc())
        .get()
        .await
}

async fn post_proposal_action(
    app: &Application,
    actor: &User,
    (session_id, proposal_id): (i64, i64),
    action: &str,
) -> laravel::testing::TestResponse {
    app.post(format!(
        "/erp/juridico/agentes/{session_id}/propostas/{proposal_id}/{action}"
    ))
    .json(json!({}))
    .header("x-inertia", "true")
    .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
    .acting_as(actor)
    .await
}

/// A user without the underlying permission cannot approve proposals.
async fn assert_limited_user_cannot_approve(
    app: &Application,
    firm_id: i64,
    limited_user: &User,
    case_id: i64,
) -> laravel::Result<()> {
    let (session, run, subtask) =
        seed_proposal_run(firm_id, limited_user, case_id, ("Sessão limitada", "Proponha")).await?;
    let ids = (firm_id, run.id, subtask.id);
    propose_all(limited_user, ids, case_id, ("lim", limited_proposal_specs(case_id))).await?;
    for lp in &proposals_of_run(run.id).await? {
        post_proposal_action(app, limited_user, (session.id, lp.id), "aprovar")
            .await
            .assert_forbidden();
    }
    Ok(())
}

/// Admin approves each proposal once; a replay (double click) returns 409.
async fn approve_proposals_once(app: &Application, admin: &User, session_id: i64, proposals: &[AgentProposal]) {
    for prop in proposals {
        post_proposal_action(app, admin, (session_id, prop.id), "aprovar")
            .await
            .assert_redirect();
        let replay = post_proposal_action(app, admin, (session_id, prop.id), "aprovar").await;
        assert_eq!(replay.status().as_u16(), 409);
    }
}

async fn assert_approvals_wrote_once(firm_id: i64, case_id: i64) -> laravel::Result<()> {
    assert_eq!(
        Task::query()
            .filter(Task::firm_id.eq(firm_id) & Task::title.eq("Revisar contestação"))
            .count()
            .await?,
        1
    );
    assert_eq!(
        VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::legal_case_id.eq(Some(case_id)))
            .count()
            .await?,
        1
    );
    let memories = FirmMemory::query()
        .filter(FirmMemory::firm_id.eq(firm_id))
        .get()
        .await?;
    let matching_mem = memories
        .iter()
        .find(|m| text(&m.title_encrypted) == "Tese de prescrição")
        .expect("approved memory");
    assert_eq!(matching_mem.legal_case_id, Some(case_id));
    assert_eq!(
        ActivityLog::query()
            .filter(ActivityLog::firm_id.eq(firm_id) & ActivityLog::action.eq("agent_proposal.approved"))
            .count()
            .await?,
        3
    );
    Ok(())
}

/// Sealed case proposals are NOT offered.
async fn assert_sealed_case_proposal_refused(
    admin: &User,
    ids: (i64, i64, i64),
    sealed_case_id: i64,
) -> laravel::Result<()> {
    let call = ToolCall {
        id: "p-sealed".to_string(),
        name: "propose_case_task".to_string(),
        arguments: json!({
            "legal_case_id": sealed_case_id,
            "title": "Não deve ser criado"
        }),
    };
    let sealed_task = call_proposal_tool(admin, ids, None, call).await?;
    assert_eq!(sealed_task.outcome, "sealed_placeholder");
    assert_eq!(
        AgentProposal::query()
            .filter(AgentProposal::run_id.eq(ids.1))
            .count()
            .await?,
        0
    );
    Ok(())
}

/// Rejecting a proposal writes nothing to tasks.
async fn assert_rejection_writes_nothing(
    app: &Application,
    admin: &User,
    session: &AgentSession,
    proposal: &AgentProposal,
    firm_id: i64,
) -> laravel::Result<()> {
    post_proposal_action(app, admin, (session.id, proposal.id), "rejeitar")
        .await
        .assert_redirect();
    assert_eq!(
        Task::query()
            .filter(Task::firm_id.eq(firm_id) & Task::title.eq("Tarefa Rejeitada"))
            .count()
            .await?,
        0
    );
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn proposals_enforce_policies_sealed_cases_idempotency_and_rejection(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _admin_profile) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;

    let open_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Processo Aberto Propostas".to_string(),
        is_sealed: false,
    })
    .await?;
    let sealed_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Processo Sigiloso Propostas".to_string(),
        is_sealed: true,
    })
    .await?;
    let limited_user = limited_proposer(firm.id).await?;
    let (session, run, subtask) =
        seed_proposal_run(firm.id, &admin, open_case.id, ("Sessão de propostas", "Proponha ações")).await?;
    let ids = (firm.id, run.id, subtask.id);

    assert_sealed_case_proposal_refused(&admin, ids, sealed_case.id).await?;

    // 2. Create 4 proposals on the open case: 1 to reject, 3 to approve (task, vault draft, memory).
    propose_all(&admin, ids, open_case.id, ("prop", admin_proposal_specs(open_case.id))).await?;
    let proposals = proposals_of_run(run.id).await?;
    assert_eq!(proposals.len(), 4);

    assert_rejection_writes_nothing(&app, &admin, &session, &proposals[0], firm.id).await?;

    assert_limited_user_cannot_approve(&app, firm.id, &limited_user, open_case.id).await?;

    // 5. Admin approves task, vault draft, and firm memory proposals -> writes once + audited.
    approve_proposals_once(&app, &admin, session.id, &proposals[1..]).await;
    assert_approvals_wrote_once(firm.id, open_case.id).await
}

async fn seed_queued_run(firm: &Firm, admin: &User, case_id: i64) -> laravel::Result<AgentRun> {
    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(case_id),
        title_encrypted: "Sessão retry propostas".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: Some(case_id),
        status: "queued".to_string(),
        prompt_encrypted: "Propor tarefa".to_string(),
        plan_json_encrypted: Some(
            serde_json::json!([{"agent_type":"processo","objective":"Propor tarefa"}]).to_string(),
        ),
        plan_revision: 1,
        plan_approved_by_id: Some(admin.id),
        plan_approved_at: Some(laravel::now().timestamp()),
        token_budget: 20_000,
        tokens_used: 0,
    })
    .await?;
    Ok(run)
}

fn retry_scripted_provider(propose_call: ToolCall, case_id: i64) -> ScriptedProvider {
    ScriptedProvider::new(vec![
        // Attempt 1 step 1: propose_case_task
        completion("", vec![propose_call.clone()], 10, "r-1"),
        // Attempt 1 step 2: fails with InvalidResponse -> escalates
        Err(app::services::agents::LlmError::InvalidResponse),
        // Attempt 2 step 1: proposes the same task again (plus >8 tool calls cap test)
        completion("", std::iter::repeat_n(propose_call, 10).collect(), 10, "r-2"),
        // Attempt 2 step 2: completes
        completion(
            &format!("Proposta registrada [processo:{}]", case_id),
            vec![],
            10,
            "r-3",
        ),
        // Synthesiser
        completion(&format!("Concluído [processo:{}]", case_id), vec![], 10, "r-4"),
    ])
}

async fn assert_retry_proposals_and_tool_calls(firm_id: i64, run_id: i64) -> laravel::Result<()> {
    let proposal_count = AgentProposal::query()
        .filter(AgentProposal::firm_id.eq(firm_id) & AgentProposal::run_id.eq(run_id))
        .count()
        .await?;
    assert_eq!(proposal_count, 1, "retry must deduplicate identical proposals");

    let tool_calls_count = AgentToolCall::query()
        .filter(AgentToolCall::firm_id.eq(firm_id) & AgentToolCall::run_id.eq(run_id))
        .count()
        .await?;
    // 1 call in attempt 1 + 8 capped calls in attempt 2 (out of 10 requested) = 9
    assert_eq!(tool_calls_count, 9, "tool calls per completion must be capped at 8");
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn subtask_retry_dedupes_proposals_and_caps_proposals_and_tool_calls(_: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    disable_auto_run(&mut firm).await?;

    let open_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Retry".to_string(),
        status: "active".to_string(),
    })
    .await?;

    let run = seed_queued_run(&firm, &admin, open_case.id).await?;

    // First attempt proposes `create_task`, then fails with InvalidResponse -> triggers retry at Balanced.
    // Second attempt proposes the EXACT same `create_task` again -> must dedupe to 1 AgentProposal row!
    let propose_call = ToolCall {
        id: "p-1".to_string(),
        name: "propose_case_task".to_string(),
        arguments: serde_json::json!({
            "legal_case_id": open_case.id,
            "title": "Revisar prazo",
            "priority": "high"
        }),
    };
    let scripted = retry_scripted_provider(propose_call, open_case.id);

    let finished = Box::pin(execute_run_with_budgets(
        &scripted,
        &admin,
        run,
        RuntimeBudgets::default(),
    ))
    .await?;
    assert_eq!(finished.status, "completed");
    assert_retry_proposals_and_tool_calls(firm.id, finished.id).await?;
    Ok(())
}
