use super::{ScriptedProvider, app_with_gemini, completion, enable_erp_ai_for_firm, setup_firm_and_admin};
use app::models::{
    ActivityLog, AgentProposal, AgentRun, AgentSession, AgentSubtask, AgentToolCall, FirmMemory, FirmUser, LegalCase,
    Permission, Profile, ProfilePermission, Task, User, VaultDocument,
};
use app::services::agent_runtime::tools::execute_tool;
use app::services::agent_runtime::{RuntimeBudgets, SubagentType, execute_run_with_budgets};
use app::services::agents::{FakeLlmProvider, ToolCall};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test(app = app_with_gemini)]
async fn proposals_enforce_policies_sealed_cases_idempotency_and_rejection(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _admin_profile) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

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

    // Give a limited user `agentes.usar` + `law.cases.view`, WITHOUT `agenda.manage`, `law.vault.manage`, `law.memory.manage`.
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
        firm_id: firm.id,
        user_id: limited_user.id,
        profile_id: limited_profile.id,
        active: true,
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(open_case.id),
        title_encrypted: "Sessão de propostas".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: Some(open_case.id),
        status: "running".to_string(),
        prompt_encrypted: "Proponha ações".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "running".to_string(),
        objective_encrypted: "Propor".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;

    let fake = FakeLlmProvider;

    // 1. Sealed case proposals are NOT offered.
    let sealed_task = execute_tool(
        &admin,
        firm.id,
        run.id,
        subtask.id,
        SubagentType::Processo,
        None,
        &fake,
        "gemini-embedding-001",
        &ToolCall {
            id: "p-sealed".to_string(),
            name: "propose_case_task".to_string(),
            arguments: json!({
                "legal_case_id": sealed_case.id,
                "title": "Não deve ser criado"
            }),
        },
    )
    .await?;
    assert_eq!(sealed_task.outcome, "sealed_placeholder");
    assert_eq!(
        AgentProposal::query()
            .filter(AgentProposal::run_id.eq(run.id))
            .count()
            .await?,
        0
    );

    // 2. Create 4 proposals on the open case: 1 to reject, 3 to approve (task, vault draft, memory).
    for (idx, (name, args)) in [
        (
            "propose_case_task",
            json!({ "legal_case_id": open_case.id, "title": "Tarefa Rejeitada" }),
        ),
        (
            "propose_case_task",
            json!({ "legal_case_id": open_case.id, "title": "Revisar contestação", "priority": "high" }),
        ),
        (
            "propose_vault_draft",
            json!({
                "legal_case_id": open_case.id,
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
                "legal_case_id": open_case.id
            }),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let out = execute_tool(
            &admin,
            firm.id,
            run.id,
            subtask.id,
            SubagentType::Processo,
            Some(open_case.id),
            &fake,
            "gemini-embedding-001",
            &ToolCall {
                id: format!("prop-{idx}"),
                name: name.to_string(),
                arguments: args,
            },
        )
        .await?;
        assert_eq!(out.outcome, "ok");
    }

    let proposals = AgentProposal::query()
        .filter(AgentProposal::run_id.eq(run.id))
        .order_by(AgentProposal::id.asc())
        .get()
        .await?;
    assert_eq!(proposals.len(), 4);

    // 3. Reject proposal 0 -> nothing written to tasks.
    app.post(format!(
        "/erp/juridico/agentes/{}/propostas/{}/rejeitar",
        session.id, proposals[0].id
    ))
    .json(json!({}))
    .acting_as(&admin)
    .await
    .assert_redirect();
    assert_eq!(
        Task::query()
            .filter(Task::firm_id.eq(firm.id) & Task::title.eq("Tarefa Rejeitada"))
            .count()
            .await?,
        0
    );

    // 4. User without underlying permission cannot approve proposals.
    let limited_session = create!(AgentSession {
        firm_id: firm.id,
        user_id: limited_user.id,
        legal_case_id: Some(open_case.id),
        title_encrypted: "Sessão limitada".to_string(),
    })
    .await?;
    let limited_run = create!(AgentRun {
        firm_id: firm.id,
        session_id: limited_session.id,
        user_id: limited_user.id,
        legal_case_id: Some(open_case.id),
        status: "running".to_string(),
        prompt_encrypted: "Proponha".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let limited_sub = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: limited_run.id,
        agent_type: "processo".to_string(),
        status: "running".to_string(),
        objective_encrypted: "Propor".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;
    for (idx, (name, args)) in [
        (
            "propose_case_task",
            json!({ "legal_case_id": open_case.id, "title": "Sem permissão tarefa" }),
        ),
        (
            "propose_vault_draft",
            json!({ "legal_case_id": open_case.id, "title": "Sem permissão cofre", "content": "Texto" }),
        ),
        (
            "propose_firm_memory",
            json!({ "title": "Sem permissão memória", "content": "Texto" }),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let out = execute_tool(
            &limited_user,
            firm.id,
            limited_run.id,
            limited_sub.id,
            SubagentType::Processo,
            Some(open_case.id),
            &fake,
            "gemini-embedding-001",
            &ToolCall {
                id: format!("lim-{idx}"),
                name: name.to_string(),
                arguments: args,
            },
        )
        .await?;
        assert_eq!(out.outcome, "ok");
    }
    let lim_props = AgentProposal::query()
        .filter(AgentProposal::run_id.eq(limited_run.id))
        .order_by(AgentProposal::id.asc())
        .get()
        .await?;
    for lp in &lim_props {
        app.post(format!(
            "/erp/juridico/agentes/{}/propostas/{}/aprovar",
            limited_session.id, lp.id
        ))
        .json(json!({}))
        .acting_as(&limited_user)
        .await
        .assert_forbidden();
    }

    // 5. Admin approves task, vault draft, and firm memory proposals -> writes once + audited.
    for prop in &proposals[1..] {
        app.post(format!(
            "/erp/juridico/agentes/{}/propostas/{}/aprovar",
            session.id, prop.id
        ))
        .json(json!({}))
        .acting_as(&admin)
        .await
        .assert_redirect();

        // Replay / double-click returns 409 and does not write a second record.
        let replay = app
            .post(format!(
                "/erp/juridico/agentes/{}/propostas/{}/aprovar",
                session.id, prop.id
            ))
            .json(json!({}))
            .acting_as(&admin)
            .await;
        assert_eq!(replay.status().as_u16(), 409);
    }

    assert_eq!(
        Task::query()
            .filter(Task::firm_id.eq(firm.id) & Task::title.eq("Revisar contestação"))
            .count()
            .await?,
        1
    );
    assert_eq!(
        VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(firm.id) & VaultDocument::legal_case_id.eq(Some(open_case.id)))
            .count()
            .await?,
        1
    );
    let memories = FirmMemory::query()
        .filter(FirmMemory::firm_id.eq(firm.id))
        .get()
        .await?;
    let matching_mem = memories
        .iter()
        .find(|m| m.title_encrypted.as_str() == "Tese de prescrição")
        .expect("approved memory");
    assert_eq!(matching_mem.legal_case_id, Some(open_case.id));
    assert_eq!(
        ActivityLog::query()
            .filter(ActivityLog::firm_id.eq(firm.id) & ActivityLog::action.eq("agent_proposal.approved"))
            .count()
            .await?,
        3
    );

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn subtask_retry_dedupes_proposals_and_caps_proposals_and_tool_calls(_: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.erp_ai_auto_run_read_only = false;
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;

    let open_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Retry".to_string(),
        status: "active".to_string(),
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(open_case.id),
        title_encrypted: "Sessão retry propostas".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: Some(open_case.id),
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
    let scripted = ScriptedProvider::new(vec![
        // Attempt 1 step 1: propose_case_task
        completion("", vec![propose_call.clone()], 10, "r-1"),
        // Attempt 1 step 2: fails with InvalidResponse -> escalates
        Err(app::services::agents::LlmError::InvalidResponse),
        // Attempt 2 step 1: proposes the same task again (plus >8 tool calls cap test)
        completion("", std::iter::repeat_n(propose_call, 10).collect(), 10, "r-2"),
        // Attempt 2 step 2: completes
        completion(
            &format!("Proposta registrada [processo:{}]", open_case.id),
            vec![],
            10,
            "r-3",
        ),
        // Synthesiser
        completion(&format!("Concluído [processo:{}]", open_case.id), vec![], 10, "r-4"),
    ]);

    let finished = Box::pin(execute_run_with_budgets(
        &scripted,
        &admin,
        run,
        RuntimeBudgets::default(),
    ))
    .await?;
    assert_eq!(finished.status, "completed");

    let proposal_count = AgentProposal::query()
        .filter(AgentProposal::firm_id.eq(firm.id) & AgentProposal::run_id.eq(finished.id))
        .count()
        .await?;
    assert_eq!(proposal_count, 1, "retry must deduplicate identical proposals");

    let tool_calls_count = AgentToolCall::query()
        .filter(AgentToolCall::firm_id.eq(firm.id) & AgentToolCall::run_id.eq(finished.id))
        .count()
        .await?;
    // 1 call in attempt 1 + 8 capped calls in attempt 2 (out of 10 requested) = 9
    assert_eq!(tool_calls_count, 9, "tool calls per completion must be capped at 8");

    Ok(())
}
