use super::{app_with_gemini, completion, enable_erp_ai, has_tool_result, setup_firm_and_admin, system_prompt};
use app::models::{
    AgentRun, AgentSession, AgentSubtask, Deadline, Firm, FirmUser, LegalCase, Permission, Profile, ProfilePermission,
    User,
};
use app::services::agent_runtime::tools::{ToolExecutionOutput, execute_tool};
use app::services::agent_runtime::{RuntimeBudgets, StoredCitations, SubagentType, execute_run_with_budgets};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, DEFAULT_EMBEDDING_DIMENSIONS, Embedding, EmbeddingRequest,
    FakeLlmProvider, LlmError, LlmProvider, ToolCall,
};
use app::services::rag;
use app::support::deadlines::HandBasis;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const ALL_TOOLS: [(SubagentType, &str); 5] = [
    (SubagentType::Processo, "get_case_summary"),
    (SubagentType::Processo, "list_case_publications"),
    (SubagentType::Prazos, "list_case_deadlines"),
    (SubagentType::Financeiro, "get_case_financial_summary"),
    (SubagentType::Documentos, "list_case_documents"),
];

/// The identifiers a tool call is executed against.
struct ToolCtx<'a> {
    user: &'a User,
    firm_id: i64,
    run_id: i64,
    subtask_id: i64,
    default_case_id: Option<i64>,
}

async fn run_tool(
    ctx: &ToolCtx<'_>,
    agent_type: SubagentType,
    call_id: &str,
    name: &str,
    arguments: serde_json::Value,
) -> laravel::Result<ToolExecutionOutput> {
    execute_tool(
        ctx.user,
        ctx.firm_id,
        ctx.run_id,
        ctx.subtask_id,
        agent_type,
        ctx.default_case_id,
        &FakeLlmProvider,
        "fake-embedding-v1",
        &ToolCall {
            id: call_id.to_string(),
            name: name.to_string(),
            arguments,
        },
    )
    .await
}

/// Runs every tool of the allowlist for the case and expects the same outcome from each.
async fn assert_every_tool_outcome(ctx: &ToolCtx<'_>, case_id: i64, outcome: &str) -> laravel::Result<()> {
    for (agent_type, tool_name) in ALL_TOOLS {
        let call_id = format!("{outcome}-{tool_name}");
        let args = json!({ "legal_case_id": case_id });
        let out = run_tool(ctx, agent_type, &call_id, tool_name, args).await?;
        assert_eq!(out.outcome, outcome, "expected {outcome} for {tool_name}");
    }
    Ok(())
}

/// Creates a user whose profile holds only `agentes.usar`.
pub(super) async fn agent_only_user(firm_id: i64, profile_name: &str) -> laravel::Result<User> {
    let agent_only_profile = create!(Profile::factory() {
        name: profile_name.to_string(),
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
        firm_id: firm_id,
        user_id: limited_user.id,
        profile_id: agent_only_profile.id,
        active: true,
    })
    .await?;
    Ok(limited_user)
}

async fn assert_allowlist_and_cross_firm(ctx: &ToolCtx<'_>, case_a: i64, case_b: i64) -> laravel::Result<()> {
    // Per-agent allowlist: `prazos` calling `get_case_financial_summary` or `buscar_documentos` -> `denied`.
    let args = json!({ "legal_case_id": case_a });
    let denied_allowlist = run_tool(
        ctx,
        SubagentType::Prazos,
        "bad-allowlist",
        "get_case_financial_summary",
        args,
    )
    .await?;
    assert_eq!(denied_allowlist.outcome, "denied");
    let args = json!({ "query": "contrato" });
    let denied_rag = run_tool(
        ctx,
        SubagentType::Prazos,
        "bad-rag-allowlist",
        "buscar_documentos",
        args,
    )
    .await?;
    assert_eq!(denied_rag.outcome, "denied");

    // Cross-firm `legal_case_id` passed by the model -> `not_found`.
    let args = json!({ "legal_case_id": case_b });
    let cross_firm = run_tool(ctx, SubagentType::Processo, "cross-firm", "get_case_summary", args).await?;
    assert_eq!(cross_firm.outcome, "not_found");
    Ok(())
}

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
    let (run, subtask) = seed_running_subtask(&firm, &admin, case_a.id).await?;
    let ctx = ToolCtx {
        user: &admin,
        firm_id: firm.id,
        run_id: run.id,
        subtask_id: subtask.id,
        default_case_id: Some(case_a.id),
    };

    // 1. Admin has all policies -> all 5 tools return `ok`.
    assert_every_tool_outcome(&ctx, case_a.id, "ok").await?;
    // 2. and 3. Allowlist and cross-firm isolation.
    assert_allowlist_and_cross_firm(&ctx, case_a.id, case_b.id).await?;

    // 4. User with `agentes.usar` ONLY (no case/pub/finance/vault permissions) -> every tool returns `denied`.
    let limited_user = agent_only_user(firm.id, "AgentOnly").await?;
    let limited = ToolCtx {
        user: &limited_user,
        ..ctx
    };
    assert_every_tool_outcome(&limited, case_a.id, "denied").await
}

async fn seed_running_subtask(firm: &Firm, admin: &User, case_id: i64) -> laravel::Result<(AgentRun, AgentSubtask)> {
    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(case_id),
        title_encrypted: "Sessão Tools".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: Some(case_id),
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
    Ok((run, subtask))
}

/// The assistant explains a deadline with the articles its stored trail cites (#429), each once and as a page shows
/// them.
#[laravel::test]
async fn the_deadline_tool_returns_the_articles_of_the_stored_trail(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Reclamação Trabalhista".to_string(),
    })
    .await?;
    let counted = json!({ "legal_basis": "Art. 775 CLT; Art. 219 CPC c/c art. 769 CLT" });
    create!(Deadline::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        calculation: Some(json!({ "rule_version": "2026-12-25.1", "trail": [
            { "legal_basis": null }, counted.clone(), counted, { "legal_basis": "Art. 62 (TODO(legal) L2)" },
        ] })),
    })
    .await?;
    let (run, subtask) = seed_running_subtask(&firm, &admin, case.id).await?;
    let ctx = ToolCtx {
        user: &admin,
        firm_id: firm.id,
        run_id: run.id,
        subtask_id: subtask.id,
        default_case_id: Some(case.id),
    };

    let args = json!({ "legal_case_id": case.id });
    let out = run_tool(&ctx, SubagentType::Prazos, "cited", "list_case_deadlines", args).await?;

    assert_eq!(
        out.result["deadlines"][0]["legal_basis"],
        json!(["Art. 775 CLT; Art. 219 CPC c/c art. 769 CLT", "Art. 62 (a confirmar)"])
    );
    Ok(())
}

/// A civil count in a criminal case may be too late: the assistant must say so, never repeat the date alone (#519).
#[laravel::test]
async fn the_deadline_tool_marks_a_civil_count_in_a_criminal_case(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    for (area, marked) in [("direito-penal", true), ("direito-civil", false)] {
        let case = create!(LegalCase::factory() { firm_id: firm.id, practice_area: Some(area.to_string()) }).await?;
        create!(Deadline::factory() { firm_id: firm.id, legal_case_id: case.id, kind: "procedural" }).await?;
        let (run, subtask) = seed_running_subtask(&firm, &admin, case.id).await?;
        let ctx = ToolCtx {
            user: &admin,
            firm_id: firm.id,
            run_id: run.id,
            subtask_id: subtask.id,
            default_case_id: Some(case.id),
        };
        let args = json!({ "legal_case_id": case.id });
        let out = run_tool(&ctx, SubagentType::Prazos, area, "list_case_deadlines", args).await?;
        assert_eq!(
            out.result["deadlines"][0]["civil_count_in_criminal_case"], marked,
            "{area}"
        );
    }
    Ok(())
}

/// A list that is cut keeps the open deadlines, says so, and tells a date set by hand from a counted one (#519).
#[laravel::test]
async fn the_deadline_tool_says_when_its_list_is_cut(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    for _ in 0..30 {
        create!(Deadline::factory() {
            firm_id: firm.id,
            legal_case_id: case.id,
            completed_at: Some(laravel::now().timestamp()),
        })
        .await?;
    }
    let open = create!(Deadline::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        title: "Réplica".to_string(),
        hand_basis: Some(HandBasis::JudgeExtension),
    })
    .await?;
    let (run, subtask) = seed_running_subtask(&firm, &admin, case.id).await?;
    let ctx = ToolCtx {
        user: &admin,
        firm_id: firm.id,
        run_id: run.id,
        subtask_id: subtask.id,
        default_case_id: Some(case.id),
    };
    let args = json!({ "legal_case_id": case.id });
    let out = run_tool(&ctx, SubagentType::Prazos, "cut", "list_case_deadlines", args)
        .await?
        .result;
    assert_eq!((&out["total"], &out["truncated"]), (&json!(31), &json!(true)));
    assert_eq!(out["deadlines"].as_array().map(Vec::len), Some(30));
    assert_eq!(out["deadlines"][0]["title"], open.title.as_str());
    assert_eq!(out["deadlines"][0]["date_set_by_hand"], true);
    assert_eq!(out["deadlines"][1]["date_set_by_hand"], false);
    Ok(())
}

struct RagSearchRunProvider {
    case_id: i64,
}

impl RagSearchRunProvider {
    fn reply(&self, sys: &str, has_tool: bool) -> Result<AgentCompletion, LlmError> {
        let case_id = self.case_id;
        if sys.contains("orquestrador") {
            let plan = json!({
                "subtasks": [
                    { "agent_type": "documentos", "objective": "Buscar via RAG" }
                ]
            });
            return completion(&plan.to_string(), vec![], 10, "rag-orch");
        }
        if sys.contains("especializado em Documentos") && !has_tool {
            let call = ToolCall {
                id: "rag-1".to_string(),
                name: "buscar_documentos".to_string(),
                arguments: json!({ "query": "Inadimplemento" }),
            };
            return completion("", vec![call], 10, "rag-sub-1");
        }
        if sys.contains("especializado") {
            return completion(&format!("Encontrado [processo:{case_id}]"), vec![], 10, "rag-sub-2");
        }
        completion(
            &format!("Resultado encontrado em [processo:{case_id}]."),
            vec![],
            10,
            "rag-synth",
        )
    }
}

impl LlmProvider for RagSearchRunProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        let sys = system_prompt(request);
        let has_tool = has_tool_result(request);
        let res = self.reply(sys, has_tool);
        Box::pin(async move { res })
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        FakeLlmProvider.embed(request)
    }
}

async fn seed_indexed_cases(firm_id: i64) -> laravel::Result<(LegalCase, LegalCase)> {
    let open_case = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Ação de Indenização RAG".to_string(),
        description: "Inadimplemento contratual de honorários.".to_string(),
    })
    .await?;
    let mut sealed_case = create!(LegalCase::factory() {
        firm_id: firm_id,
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

    let embedding_model = laravel::config()
        .section::<app::config::services::Gemini>()
        .embedding_model();
    for case_id in [open_case.id, sealed_case.id] {
        rag::index_legal_case(
            firm_id,
            case_id,
            &FakeLlmProvider,
            &embedding_model,
            DEFAULT_EMBEDDING_DIMENSIONS,
        )
        .await?;
    }
    Ok((open_case, sealed_case))
}

async fn seed_rag_probe(firm: &Firm, admin: &User, open_case: i64) -> laravel::Result<(AgentSession, AgentSubtask)> {
    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(open_case),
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
    Ok((session, subtask_probe))
}

/// A full run with the `documentos` agent calling `buscar_documentos` returns a citable ref and cites it.
async fn assert_rag_run_cites_only_open_case(
    firm_id: i64,
    admin: &User,
    session_id: i64,
    (open_case, sealed_case): (i64, i64),
) -> laravel::Result<()> {
    let run_full = create!(AgentRun {
        firm_id: firm_id,
        session_id: session_id,
        user_id: admin.id,
        legal_case_id: Some(open_case),
        status: "queued".to_string(),
        prompt_encrypted: "Busque documentos".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let finished = execute_run_with_budgets(
        &RagSearchRunProvider { case_id: open_case },
        admin,
        run_full,
        RuntimeBudgets::default(),
    )
    .await?;
    assert_eq!(finished.status, "completed");
    let stored: StoredCitations =
        serde_json::from_str(finished.citations_json_encrypted.as_ref().unwrap().as_str()).unwrap();
    let cites = |case_id: i64| {
        let ref_key = format!("processo:{case_id}");
        stored.citations.iter().any(|c| c.ref_key == ref_key)
    };
    assert!(cites(open_case));
    assert!(!cites(sealed_case));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn buscar_documentos_respects_permissions_excludes_sealed_and_cites_sources(
    _: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let (open_case, sealed_case) = seed_indexed_cases(firm.id).await?;

    // User without `law.cases.view` or `law.memory.view` gets 0 hits from `buscar_documentos`.
    let limited_user = agent_only_user(firm.id, "AgentOnlyRag").await?;
    let (session, subtask_probe) = seed_rag_probe(&firm, &admin, open_case.id).await?;
    let ctx = ToolCtx {
        user: &limited_user,
        firm_id: firm.id,
        run_id: subtask_probe.run_id,
        subtask_id: subtask_probe.id,
        default_case_id: None,
    };

    let args = json!({ "query": "Inadimplemento" });
    let limited_out = run_tool(&ctx, SubagentType::Documentos, "rag-limited", "buscar_documentos", args).await?;
    assert_eq!(limited_out.outcome, "ok");
    assert_eq!(limited_out.result["hits"].as_array().unwrap().len(), 0);

    // Targeting a sealed case returns sealed_placeholder.
    let admin_ctx = ToolCtx { user: &admin, ..ctx };
    let args = json!({ "query": "sigiloso", "legal_case_id": sealed_case.id });
    let sealed_out = run_tool(
        &admin_ctx,
        SubagentType::Documentos,
        "rag-sealed",
        "buscar_documentos",
        args,
    )
    .await?;
    assert_eq!(sealed_out.outcome, "sealed_placeholder");

    assert_rag_run_cites_only_open_case(firm.id, &admin, session.id, (open_case.id, sealed_case.id)).await
}
