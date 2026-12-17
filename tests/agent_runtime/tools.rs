use super::{app_with_gemini, completion, enable_erp_ai_for_firm, setup_firm_and_admin};
use app::models::{
    AgentRun, AgentSession, AgentSubtask, Firm, FirmUser, LegalCase, Permission, Profile, ProfilePermission, User,
};
use app::services::agent_runtime::tools::execute_tool;
use app::services::agent_runtime::{RuntimeBudgets, StoredCitations, SubagentType, execute_run_with_budgets};
use app::services::agents::{
    AgentCompletion, AgentTurn, BoxFuture, CompletionRequest, DEFAULT_EMBEDDING_DIMENSIONS, Embedding,
    EmbeddingRequest, FakeLlmProvider, LlmError, LlmProvider, MessageRole, ToolCall,
};
use app::services::rag;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn tools_enforce_policies_allowlist_and_case_visibility(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let firm_b = create!(Firm::factory() {}).await?;
    let case_a = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Visível".to_string(),
    })
    .await?;
    let case_b = create!(LegalCase::factory() {
        firm_id: firm_b.id,
        title: "Caso Outro Escritório".to_string(),
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(case_a.id),
        title_encrypted: "Sessão Tools".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: Some(case_a.id),
        status: "running".to_string(),
        prompt_encrypted: "Tools".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "running".to_string(),
        objective_encrypted: "Obj".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;

    // 1. Admin has all policies -> all 5 tools return `ok`.
    let fake_provider = FakeLlmProvider;
    for (agent_type, tool_name) in [
        (SubagentType::Processo, "get_case_summary"),
        (SubagentType::Processo, "list_case_publications"),
        (SubagentType::Prazos, "list_case_deadlines"),
        (SubagentType::Financeiro, "get_case_financial_summary"),
        (SubagentType::Documentos, "list_case_documents"),
    ] {
        let out = execute_tool(
            &admin,
            firm.id,
            run.id,
            subtask.id,
            agent_type,
            Some(case_a.id),
            &fake_provider,
            "fake-embedding-v1",
            &ToolCall {
                id: format!("ok-{tool_name}"),
                name: tool_name.to_string(),
                arguments: json!({ "legal_case_id": case_a.id }),
            },
        )
        .await?;
        assert_eq!(out.outcome, "ok", "expected ok for {tool_name}");
    }

    // 2. Per-agent allowlist: `prazos` calling `get_case_financial_summary` or `buscar_documentos` -> `denied`.
    let denied_allowlist = execute_tool(
        &admin,
        firm.id,
        run.id,
        subtask.id,
        SubagentType::Prazos,
        Some(case_a.id),
        &fake_provider,
        "fake-embedding-v1",
        &ToolCall {
            id: "bad-allowlist".to_string(),
            name: "get_case_financial_summary".to_string(),
            arguments: json!({ "legal_case_id": case_a.id }),
        },
    )
    .await?;
    assert_eq!(denied_allowlist.outcome, "denied");
    let denied_rag = execute_tool(
        &admin,
        firm.id,
        run.id,
        subtask.id,
        SubagentType::Prazos,
        Some(case_a.id),
        &fake_provider,
        "fake-embedding-v1",
        &ToolCall {
            id: "bad-rag-allowlist".to_string(),
            name: "buscar_documentos".to_string(),
            arguments: json!({ "query": "contrato" }),
        },
    )
    .await?;
    assert_eq!(denied_rag.outcome, "denied");

    // 3. Cross-firm `legal_case_id` passed by the model -> `not_found`.
    let cross_firm = execute_tool(
        &admin,
        firm.id,
        run.id,
        subtask.id,
        SubagentType::Processo,
        Some(case_a.id),
        &fake_provider,
        "fake-embedding-v1",
        &ToolCall {
            id: "cross-firm".to_string(),
            name: "get_case_summary".to_string(),
            arguments: json!({ "legal_case_id": case_b.id }),
        },
    )
    .await?;
    assert_eq!(cross_firm.outcome, "not_found");

    // 4. User with `agentes.usar` ONLY (no case/pub/finance/vault permissions) -> every tool returns `denied`.
    let agent_only_profile = create!(Profile::factory() {
        name: "AgentOnly".to_string(),
    })
    .await?;
    let use_perm = Permission::query()
        .filter(Permission::key.eq("agentes.usar"))
        .first_or_fail()
        .await?;
    create!(ProfilePermission {
        profile_id: agent_only_profile.id,
        permission_id: use_perm.id,
    })
    .await?;
    let limited_user = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: limited_user.id,
        profile_id: agent_only_profile.id,
        active: true,
    })
    .await?;

    for (agent_type, tool_name) in [
        (SubagentType::Processo, "get_case_summary"),
        (SubagentType::Processo, "list_case_publications"),
        (SubagentType::Prazos, "list_case_deadlines"),
        (SubagentType::Financeiro, "get_case_financial_summary"),
        (SubagentType::Documentos, "list_case_documents"),
    ] {
        let out = execute_tool(
            &limited_user,
            firm.id,
            run.id,
            subtask.id,
            agent_type,
            Some(case_a.id),
            &fake_provider,
            "fake-embedding-v1",
            &ToolCall {
                id: format!("denied-{tool_name}"),
                name: tool_name.to_string(),
                arguments: json!({ "legal_case_id": case_a.id }),
            },
        )
        .await?;
        assert_eq!(out.outcome, "denied", "expected denied for {tool_name}");
    }

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn buscar_documentos_respects_permissions_excludes_sealed_and_cites_sources(
    _: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

    let open_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Ação de Indenização RAG".to_string(),
        description: "Inadimplemento contratual de honorários.".to_string(),
    })
    .await?;
    let mut sealed_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Temp".to_string(),
    })
    .await?;
    sealed_case
        .write_text(
            app::models::legal_case::CaseText {
                title: "SEGREDO_RAG_OCULTO".to_string(),
                case_number: None,
                subject: None,
                opposing_party: None,
                description: Some("Conteúdo sigiloso que nunca deve ser indexado.".to_string()),
            },
            true,
        )
        .await?;

    let fake = FakeLlmProvider;
    let embedding_model = laravel::config()
        .section::<app::config::services::Gemini>()
        .embedding_model();
    rag::index_legal_case(
        firm.id,
        open_case.id,
        &fake,
        &embedding_model,
        DEFAULT_EMBEDDING_DIMENSIONS,
    )
    .await?;
    rag::index_legal_case(
        firm.id,
        sealed_case.id,
        &fake,
        &embedding_model,
        DEFAULT_EMBEDDING_DIMENSIONS,
    )
    .await?;

    // User without `law.cases.view` or `law.memory.view` gets 0 hits from `buscar_documentos`.
    let agent_only_profile = create!(Profile::factory() {
        name: "AgentOnlyRag".to_string(),
    })
    .await?;
    let use_perm = Permission::query()
        .filter(Permission::key.eq("agentes.usar"))
        .first_or_fail()
        .await?;
    create!(ProfilePermission {
        profile_id: agent_only_profile.id,
        permission_id: use_perm.id,
    })
    .await?;
    let limited_user = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: limited_user.id,
        profile_id: agent_only_profile.id,
        active: true,
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(open_case.id),
        title_encrypted: "Busca RAG".to_string(),
    })
    .await?;
    let run_probe = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "running".to_string(),
        prompt_encrypted: "Busca".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let subtask_probe = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: run_probe.id,
        agent_type: "documentos".to_string(),
        status: "running".to_string(),
        objective_encrypted: "Buscar".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;

    let limited_out = execute_tool(
        &limited_user,
        firm.id,
        run_probe.id,
        subtask_probe.id,
        SubagentType::Documentos,
        None,
        &fake,
        "fake-embedding-v1",
        &ToolCall {
            id: "rag-limited".to_string(),
            name: "buscar_documentos".to_string(),
            arguments: json!({ "query": "Inadimplemento" }),
        },
    )
    .await?;
    assert_eq!(limited_out.outcome, "ok");
    assert_eq!(limited_out.result["hits"].as_array().unwrap().len(), 0);

    // Targeting a sealed case returns sealed_placeholder.
    let sealed_out = execute_tool(
        &admin,
        firm.id,
        run_probe.id,
        subtask_probe.id,
        SubagentType::Documentos,
        None,
        &fake,
        "fake-embedding-v1",
        &ToolCall {
            id: "rag-sealed".to_string(),
            name: "buscar_documentos".to_string(),
            arguments: json!({ "query": "sigiloso", "legal_case_id": sealed_case.id }),
        },
    )
    .await?;
    assert_eq!(sealed_out.outcome, "sealed_placeholder");

    // Full run with `documentos` agent calling `buscar_documentos` returns citable ref and is cited.
    struct RagSearchRunProvider {
        case_id: i64,
    }
    impl LlmProvider for RagSearchRunProvider {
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
            let case_id = self.case_id;
            let res = if sys.contains("orquestrador") {
                completion(
                    &json!({
                        "subtasks": [
                            { "agent_type": "documentos", "objective": "Buscar via RAG" }
                        ]
                    })
                    .to_string(),
                    vec![],
                    10,
                    "rag-orch",
                )
            } else if sys.contains("especializado em Documentos") && !has_tool {
                completion(
                    "",
                    vec![ToolCall {
                        id: "rag-1".to_string(),
                        name: "buscar_documentos".to_string(),
                        arguments: json!({ "query": "Inadimplemento" }),
                    }],
                    10,
                    "rag-sub-1",
                )
            } else if sys.contains("especializado") {
                completion(&format!("Encontrado [processo:{case_id}]"), vec![], 10, "rag-sub-2")
            } else {
                completion(
                    &format!("Resultado encontrado em [processo:{case_id}]."),
                    vec![],
                    10,
                    "rag-synth",
                )
            };
            Box::pin(async move { res })
        }
        fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
            FakeLlmProvider.embed(request)
        }
    }

    let run_full = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: Some(open_case.id),
        status: "queued".to_string(),
        prompt_encrypted: "Busque documentos".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let finished = execute_run_with_budgets(
        &RagSearchRunProvider { case_id: open_case.id },
        &admin,
        run_full,
        RuntimeBudgets::default(),
    )
    .await?;
    assert_eq!(finished.status, "completed");
    let stored: StoredCitations =
        serde_json::from_str(finished.citations_json_encrypted.as_ref().unwrap().as_str()).unwrap();
    assert!(
        stored
            .citations
            .iter()
            .any(|c| c.ref_key == format!("processo:{}", open_case.id))
    );
    assert!(
        !stored
            .citations
            .iter()
            .any(|c| c.ref_key == format!("processo:{}", sealed_case.id))
    );

    Ok(())
}
