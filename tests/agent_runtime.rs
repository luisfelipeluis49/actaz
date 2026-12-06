use std::collections::VecDeque;
use std::future::IntoFuture;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::models::deadline::{NewDeadline, create_deadline_for_case_by};
use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::{
    AgentMessageRecord, AgentRun, AgentSession, AgentSubtask, AgentToolCall, CourtCredential, Firm, FirmUser,
    LegalCase, Profile, User,
};
use app::services::agent_runtime::{RuntimeBudgets, RuntimeLlmOverride, SEALED_PLACEHOLDER, execute_run_with_budgets};
use app::services::agents::{
    AgentCompletion, AgentTurn, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider,
    MessageRole, TokenUsage, ToolCall,
};
use app::services::vault::{NewDocument, store_bytes};
use app::support::deadlines::{CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::json;
use tokio::sync::Barrier;

#[derive(Default)]
struct ScriptedProvider {
    captured_requests: Mutex<Vec<CompletionRequest>>,
    responses: Mutex<VecDeque<Result<AgentCompletion, LlmError>>>,
    barrier: Option<Arc<Barrier>>,
}

impl ScriptedProvider {
    fn new(responses: impl IntoIterator<Item = Result<AgentCompletion, LlmError>>) -> Self {
        Self {
            captured_requests: Mutex::new(Vec::new()),
            responses: Mutex::new(responses.into_iter().collect()),
            barrier: None,
        }
    }

    fn requests(&self) -> Vec<CompletionRequest> {
        self.captured_requests.lock().unwrap().clone()
    }
}

impl LlmProvider for ScriptedProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        self.captured_requests.lock().unwrap().push(request.clone());
        let is_subagent = request.turns.iter().any(|t| match t {
            AgentTurn::Message(m) => m.role == MessageRole::System && m.content.contains("agente especializado"),
            _ => false,
        });
        let barrier = self.barrier.clone();
        let next = self.responses.lock().unwrap().pop_front();
        Box::pin(async move {
            if is_subagent && let Some(b) = barrier {
                b.wait().await;
            }
            next.unwrap_or_else(|| {
                Ok(AgentCompletion {
                    content: "Resposta padrão [sem fonte vinculada]".to_string(),
                    provider: "fake".to_string(),
                    model: "fake-balanced-v1".to_string(),
                    tool_calls: Vec::new(),
                    citations: Vec::new(),
                    finish_reason: Some("completed".to_string()),
                    usage: Some(TokenUsage {
                        input_tokens: Some(10),
                        output_tokens: Some(20),
                        thought_tokens: None,
                        total_tokens: Some(30),
                    }),
                    request_id: Some("req-default".to_string()),
                    continuation: None,
                })
            })
        })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

fn app_with_gemini() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

fn completion(
    content: &str,
    tool_calls: Vec<ToolCall>,
    total_tokens: u64,
    req_id: &str,
) -> Result<AgentCompletion, LlmError> {
    Ok(AgentCompletion {
        content: content.to_string(),
        provider: "fake".to_string(),
        model: "fake-balanced-v1".to_string(),
        tool_calls,
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: Some(TokenUsage {
            input_tokens: Some(total_tokens / 2),
            output_tokens: Some(total_tokens - total_tokens / 2),
            thought_tokens: None,
            total_tokens: Some(total_tokens),
        }),
        request_id: Some(req_id.to_string()),
        continuation: None,
    })
}

async fn setup_firm_and_admin(app: &Application) -> laravel::Result<(Firm, User, Profile)> {
    app.seed(app::seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    Ok((firm, admin, admin_profile))
}

async fn enable_erp_ai_for_firm(firm: &mut Firm, admin: &User) -> laravel::Result<()> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some(DEFAULT_WEBSITE_TRANSFER_DESTINATION.to_string());
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some("2026-12-05".to_string());
    identity.erp_ai_confirmed_by = Some(admin.id);
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    Ok(())
}

/// Structural guard equivalent to #28: only `case_context.rs` in `agent_runtime` may touch `LegalCase`,
/// and no file in `agent_runtime` may touch `CourtCredential`, `sealed_text`, or `secrecy_lift_decision`.
#[test]
fn agent_runtime_only_accesses_cases_through_case_context() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/services/agent_runtime");
    let mut file_count = 0;
    for entry in std::fs::read_dir(dir).expect("agent_runtime dir") {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let source = std::fs::read_to_string(&path).expect("read source");
        file_count += 1;

        for word in [
            "CourtCredential",
            "court_credential",
            "sealed_text",
            "secrecy_lift_decision",
        ] {
            assert!(
                !source.contains(word),
                "{name} must not reference {word} (AGENTS.md §5.3)"
            );
        }

        if name != "case_context.rs" {
            for word in ["LegalCase", "legal_cases", ".text()"] {
                assert!(
                    !source.contains(word),
                    "{name} must access cases only through case_context.rs (found {word})"
                );
            }
        }
    }
    assert_eq!(file_count, 6);
}

#[laravel::test]
async fn gate_rbac_and_opt_in_flow_enforce_prerequisites(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin(&app).await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("collaborator");

    // User without `agentes.usar` gets 403.
    app.get("/erp/juridico/agentes")
        .acting_as(&collaborator)
        .await
        .assert_forbidden();

    // Admin sees "not configured" when GEMINI_API_KEY/PAID_SERVICES/opt-in are off.
    let res = app.get("/erp/juridico/agentes").acting_as(&admin).await;
    res.assert_ok().assert_header("cache-control", "private, no-store");
    let page = res.assert_inertia();
    assert!(page.page().encrypt_history);
    assert_eq!(page.page().props["ai_enabled"], json!(false));

    // Posting while gate is off returns 422 without touching provider.
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Resuma o processo" }))
        .acting_as(&admin)
        .await
        .assert_unprocessable();

    // Stale revision guard on /adm/site-identity/{firm_id}/erp-ai.
    app.patch(format!("/adm/site-identity/{}", firm.id))
        .json(json!({
            "transfer_mechanism": "anpd_standard_contractual_clauses",
            "transfer_destination_countries": "Estados Unidos"
        }))
        .acting_as(&admin)
        .await
        .assert_redirect();

    // Revision 0 is now stale (saving changed it to 1).
    app.post(format!("/adm/site-identity/{}/erp-ai", firm.id))
        .json(json!({ "action": "enable", "transfer_settings_revision": 0 }))
        .acting_as(&admin)
        .await
        .assert_unprocessable();

    // Revision 1 succeeds.
    app.post(format!("/adm/site-identity/{}/erp-ai", firm.id))
        .json(json!({ "action": "enable", "transfer_settings_revision": 1 }))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let updated_firm = Firm::find_or_fail(firm.id).await?;
    assert!(updated_firm.public_site_identity.as_ref().unwrap().erp_ai_is_enabled());

    // Changing transfer settings while IA no ERP is enabled is rejected.
    app.patch(format!("/adm/site-identity/{}", firm.id))
        .json(json!({
            "transfer_mechanism": "anpd_standard_contractual_clauses",
            "transfer_destination_countries": "Brasil"
        }))
        .acting_as(&admin)
        .await
        .assert_unprocessable();

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn tenant_isolation_and_private_sessions_return_404(app: Application) -> laravel::Result<()> {
    let (mut firm_a, admin_a, admin_profile) = setup_firm_and_admin(&app).await?;
    enable_erp_ai_for_firm(&mut firm_a, &admin_a).await?;

    // Second user in firm_a with `agentes.usar`.
    let other_user_a = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: other_user_a.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    // Firm B user.
    let firm_b = create!(Firm::factory() {}).await?;
    let admin_b = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let case_b = create!(LegalCase::factory() {
        firm_id: firm_b.id,
        title: "Caso Secreto B".to_string(),
    })
    .await?;

    let session_a = create!(AgentSession {
        firm_id: firm_a.id,
        user_id: admin_a.id,
        legal_case_id: None,
        title_encrypted: "Sessão privada do admin A".to_string(),
    })
    .await?;

    // Same-firm other admin cannot view admin_a's session -> 404.
    app.get(format!("/erp/juridico/agentes/{}", session_a.id))
        .acting_as(&other_user_a)
        .await
        .assert_not_found();

    // Cross-firm admin cannot view admin_a's session -> 404.
    app.get(format!("/erp/juridico/agentes/{}", session_a.id))
        .acting_as(&admin_b)
        .await
        .assert_not_found();

    // admin_a cannot link firm_b's case -> 404.
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Analise o processo", "legal_case_id": case_b.id }))
        .acting_as(&admin_a)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn parallel_subagents_execute_and_cite_sources_with_append_only_audit(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin(&app).await?;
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

#[laravel::test(app = app_with_gemini)]
async fn sealed_case_never_leaks_to_provider_requests(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin(&app).await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

    let secret_title = "SIGILO_ULTRA_SECRETO_XYZ";
    let secret_cnj = "0009999-88.2026.8.26.0100";
    let secret_party = "PARTE_CONTRARIA_SECRETA_ABC";
    let secret_login = "LOGIN_TRIBUNAL_SECRETO";

    let mut sealed_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Temp".to_string(),
    })
    .await?;
    sealed_case
        .write_text(
            app::models::legal_case::CaseText {
                title: secret_title.to_string(),
                case_number: Some(secret_cnj.to_string()),
                subject: Some("ASSUNTO_SECRETO".to_string()),
                opposing_party: Some(secret_party.to_string()),
                description: Some("DESCRICAO_SECRETA".to_string()),
            },
            true,
        )
        .await?;

    create!(CourtCredential {
        firm_id: firm.id,
        legal_case_id: Some(sealed_case.id),
        court_ref: Some("8.26".to_string()),
        portal_name: "e-SAJ TJSP".to_string(),
        login: secret_login.to_string(),
        password: "SENHA_SECRETA".to_string(),
    })
    .await?;

    let plan_json = json!({
        "subtasks": [
            { "agent_type": "processo", "objective": "Consultar processo" },
            { "agent_type": "prazos", "objective": "Consultar prazos" }
        ]
    })
    .to_string();

    let scripted = Arc::new(ScriptedProvider::new([
        completion(&plan_json, vec![], 20, "s1"),
        completion(
            "",
            vec![ToolCall {
                id: "tc1".to_string(),
                name: "get_case_summary".to_string(),
                arguments: json!({ "legal_case_id": sealed_case.id }),
            }],
            20,
            "s2",
        ),
        completion(
            "",
            vec![ToolCall {
                id: "tc2".to_string(),
                name: "list_case_deadlines".to_string(),
                arguments: json!({ "legal_case_id": sealed_case.id }),
            }],
            20,
            "s3",
        ),
        completion(SEALED_PLACEHOLDER, vec![], 20, "s4"),
        completion(SEALED_PLACEHOLDER, vec![], 20, "s5"),
        completion(
            &format!("{} [processo:{}]", SEALED_PLACEHOLDER, sealed_case.id),
            vec![],
            20,
            "s6",
        ),
    ]));

    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    app.post("/erp/juridico/agentes")
        .json(json!({
            "prompt": "Qual o resumo do processo?",
            "legal_case_id": sealed_case.id
        }))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let requests = scripted.requests();
    assert!(!requests.is_empty());
    let serialized = serde_json::to_string(&requests).unwrap();
    for secret in [
        secret_title,
        secret_cnj,
        secret_party,
        secret_login,
        "ASSUNTO_SECRETO",
        "DESCRICAO_SECRETA",
    ] {
        assert!(
            !serialized.contains(secret),
            "sealed secret {secret} leaked into provider request!"
        );
    }
    assert!(serialized.contains(SEALED_PLACEHOLDER));

    Ok(())
}

#[laravel::test]
async fn step_limit_token_budget_and_partial_failure_behave_deterministically(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin(&app).await?;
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
