use std::collections::VecDeque;
use std::future::IntoFuture;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::jobs::RunAgentSession;
use app::models::deadline::{NewDeadline, create_deadline_for_case_by};
use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::{
    ActivityLog, AgentMessageRecord, AgentPlanRevision, AgentProposal, AgentRun, AgentSession, AgentSubtask,
    AgentToolCall, AgentToolCallCase, CaseFeeAgreement, CourtCredential, Firm, FirmMemory, FirmUser, LegalCase,
    Permission, Profile, ProfilePermission, Publication, Task, User, VaultDocument,
};
use app::services::agent_runtime::{
    RuntimeBudgets, RuntimeLlmOverride, SEALED_PLACEHOLDER, StoredCitations, SubagentType, execute_run_with_budgets,
    tools::execute_tool,
};
use app::services::agents::{
    AgentCompletion, AgentTurn, BoxFuture, CompletionRequest, DEFAULT_EMBEDDING_DIMENSIONS, Embedding,
    EmbeddingRequest, FakeLlmProvider, LlmError, LlmProvider, MessageRole, TokenUsage, ToolCall,
};
use app::services::rag;
use app::services::vault::{NewDocument, store_bytes};
use app::support::deadlines::{CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind};
use laravel::db;
use laravel::model::{create, update};
use laravel::queue::dispatch;
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::json;
use tokio::sync::Barrier;

#[derive(Default)]
struct ScriptedProvider {
    captured_requests: Mutex<Vec<CompletionRequest>>,
    responses: Mutex<VecDeque<Result<AgentCompletion, LlmError>>>,
}

impl ScriptedProvider {
    fn new(responses: impl IntoIterator<Item = Result<AgentCompletion, LlmError>>) -> Self {
        Self {
            captured_requests: Mutex::new(Vec::new()),
            responses: Mutex::new(responses.into_iter().collect()),
        }
    }

    fn requests(&self) -> Vec<CompletionRequest> {
        self.captured_requests.lock().unwrap().clone()
    }
}

impl LlmProvider for ScriptedProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        self.captured_requests.lock().unwrap().push(request.clone());
        let next = self.responses.lock().unwrap().pop_front();
        Box::pin(async move {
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

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        FakeLlmProvider.embed(request)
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
    identity.erp_ai_auto_run_read_only = true;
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
    assert_eq!(file_count, 7);
}

#[laravel::test]
async fn gate_rbac_and_opt_in_flow_enforce_prerequisites(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin(&app).await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("collaborator");

    // User without `agentes.usar` gets 403 on index, create, show, and runs.
    let existing_session = create!(AgentSession {
        firm_id: firm.id,
        user_id: collaborator.id,
        legal_case_id: None,
        title_encrypted: "Sessão".to_string(),
    })
    .await?;
    app.get("/erp/juridico/agentes")
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Resuma o processo" }))
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    app.get(format!("/erp/juridico/agentes/{}", existing_session.id))
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    app.post(format!("/erp/juridico/agentes/{}/runs", existing_session.id))
        .json(json!({ "prompt": "Nova pergunta" }))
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

    // Stale revision guard on /adm/site-identity/{firm_id}/erp-ai mentions "IA no ERP".
    let stale_res = app
        .post(format!("/adm/site-identity/{}/erp-ai", firm.id))
        .json(json!({ "action": "enable", "transfer_settings_revision": 0 }))
        .acting_as(&admin)
        .await;
    stale_res.assert_unprocessable();
    assert!(stale_res.text().contains("IA no ERP"));

    // Revision 1 succeeds.
    app.post(format!("/adm/site-identity/{}/erp-ai", firm.id))
        .json(json!({ "action": "enable", "transfer_settings_revision": 1 }))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let updated_firm = Firm::find_or_fail(firm.id).await?;
    let id_before = updated_firm.public_site_identity.clone().unwrap();
    assert!(id_before.erp_ai_is_enabled());

    // Saving site identity (non-transfer fields) and toggling website assistant cannot alter erp_ai_* fields.
    app.patch(format!("/adm/site-identity/{}", firm.id))
        .json(json!({
            "responsible_name": "Novo Responsável",
            "registrations": "SP 12345",
            "revocation_email": "privacidade@example.test",
            "transfer_mechanism": "anpd_standard_contractual_clauses",
            "transfer_destination_countries": "Estados Unidos"
        }))
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.post(format!("/adm/site-identity/{}/website-assistant", firm.id))
        .json(json!({ "action": "enable", "transfer_settings_revision": 1 }))
        .acting_as(&admin)
        .await
        .assert_redirect();
    let id_after = Firm::find_or_fail(firm.id).await?.public_site_identity.unwrap();
    assert_eq!(id_after.erp_ai_enabled, id_before.erp_ai_enabled);
    assert_eq!(id_after.erp_ai_confirmed_on, id_before.erp_ai_confirmed_on);
    assert_eq!(id_after.erp_ai_confirmed_by, id_before.erp_ai_confirmed_by);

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

    // Same-firm other admin cannot view or post runs to admin_a's session -> 404.
    app.get(format!("/erp/juridico/agentes/{}", session_a.id))
        .acting_as(&other_user_a)
        .await
        .assert_not_found();
    app.post(format!("/erp/juridico/agentes/{}/runs", session_a.id))
        .json(json!({ "prompt": "Tentativa indevida" }))
        .acting_as(&other_user_a)
        .await
        .assert_not_found();

    // Cross-firm admin cannot view or post runs to admin_a's session -> 404.
    app.get(format!("/erp/juridico/agentes/{}", session_a.id))
        .acting_as(&admin_b)
        .await
        .assert_not_found();
    app.post(format!("/erp/juridico/agentes/{}/runs", session_a.id))
        .json(json!({ "prompt": "Tentativa cross-firm" }))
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

    // Also attach a publication, deadline, fee agreement, and vault document to the sealed case.
    create!(Publication::factory() {
        firm_id: firm.id,
        legal_case_id: Some(sealed_case.id),
        raw_text: "PUBLICACAO_SIGILOSA_SECRETA".to_string(),
        case_number: Some(secret_cnj.to_string()),
    })
    .await?;
    Box::pin(create_deadline_for_case_by(
        &sealed_case,
        Some(admin.id),
        NewDeadline {
            title: "PRAZO_SIGILOSO_SECRETO".to_string(),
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
    let admin_membership = FirmUser::active_in_firm(admin.id, firm.id).await?.unwrap();
    create!(CaseFeeAgreement {
        firm_id: firm.id,
        legal_case_id: sealed_case.id,
        version: 1,
        fee_kind: "contratual_fixo".to_string(),
        amount_cents: Some(987_654),
        effective_on: civil::date(2026, 12, 1),
        created_by: admin_membership.id,
    })
    .await?;
    Box::pin(store_bytes(
        firm.id,
        NewDocument {
            title: "DOCUMENTO_SIGILOSO_SECRETO",
            kind: "contract",
            legal_case_id: Some(sealed_case.id),
            contact_id: None,
            uploaded_by_id: Some(admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4\n%secret\n".to_vec(),
    ))
    .await?;

    let plan_json = json!({
        "subtasks": [
            { "agent_type": "processo", "objective": "Consultar processo e publicações" },
            { "agent_type": "prazos", "objective": "Consultar prazos" },
            { "agent_type": "financeiro", "objective": "Consultar financeiro" },
            { "agent_type": "documentos", "objective": "Consultar documentos" }
        ]
    })
    .to_string();

    struct SealedAllToolsProvider {
        plan_json: String,
        case_id: i64,
        captured: Mutex<Vec<CompletionRequest>>,
    }
    impl LlmProvider for SealedAllToolsProvider {
        fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
            self.captured.lock().unwrap().push(request.clone());
            let sys = request
                .turns
                .iter()
                .find_map(|t| match t {
                    AgentTurn::Message(m) if m.role == MessageRole::System => Some(m.content.as_str()),
                    _ => None,
                })
                .unwrap_or("");
            let tool_count = request
                .turns
                .iter()
                .filter(|t| matches!(t, AgentTurn::ToolResult { .. }))
                .count();
            let case_id = self.case_id;
            let res = if sys.contains("orquestrador") {
                completion(&self.plan_json, vec![], 20, "s-orch")
            } else if sys.contains("especializado em Processos") && tool_count == 0 {
                completion(
                    "",
                    vec![
                        ToolCall {
                            id: "tc-sum".to_string(),
                            name: "get_case_summary".to_string(),
                            arguments: json!({ "legal_case_id": case_id }),
                        },
                        ToolCall {
                            id: "tc-pub".to_string(),
                            name: "list_case_publications".to_string(),
                            arguments: json!({ "legal_case_id": case_id }),
                        },
                    ],
                    20,
                    "s-proc-1",
                )
            } else if sys.contains("especializado em Prazos") && tool_count == 0 {
                completion(
                    "",
                    vec![ToolCall {
                        id: "tc-dl".to_string(),
                        name: "list_case_deadlines".to_string(),
                        arguments: json!({ "legal_case_id": case_id }),
                    }],
                    20,
                    "s-prazos-1",
                )
            } else if sys.contains("especializado Financeiro") && tool_count == 0 {
                completion(
                    "",
                    vec![ToolCall {
                        id: "tc-fin".to_string(),
                        name: "get_case_financial_summary".to_string(),
                        arguments: json!({ "legal_case_id": case_id }),
                    }],
                    20,
                    "s-fin-1",
                )
            } else if sys.contains("especializado em Documentos") && tool_count == 0 {
                completion(
                    "",
                    vec![ToolCall {
                        id: "tc-doc".to_string(),
                        name: "list_case_documents".to_string(),
                        arguments: json!({ "legal_case_id": case_id }),
                    }],
                    20,
                    "s-doc-1",
                )
            } else if sys.contains("especializado") {
                completion(SEALED_PLACEHOLDER, vec![], 20, "s-sub-done")
            } else {
                completion(
                    &format!("{SEALED_PLACEHOLDER} [processo:{case_id}]"),
                    vec![],
                    20,
                    "s-synth",
                )
            };
            Box::pin(async move { res })
        }
        fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
            Box::pin(async { Err(LlmError::NotConfigured) })
        }
    }

    let scripted = Arc::new(SealedAllToolsProvider {
        plan_json,
        case_id: sealed_case.id,
        captured: Mutex::new(Vec::new()),
    });

    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    Box::pin(
        app.post("/erp/juridico/agentes")
            .json(json!({
                "prompt": "Qual o resumo do processo?",
                "legal_case_id": sealed_case.id
            }))
            .acting_as(&admin)
            .into_future(),
    )
    .await
    .assert_redirect();

    let requests = scripted.captured.lock().unwrap().clone();
    assert!(!requests.is_empty());
    let serialized = serde_json::to_string(&requests).unwrap();
    let forbidden = [
        secret_title,
        secret_cnj,
        secret_party,
        secret_login,
        "ASSUNTO_SECRETO",
        "DESCRICAO_SECRETA",
        "PUBLICACAO_SIGILOSA_SECRETA",
        "PRAZO_SIGILOSO_SECRETO",
        "987654",
        "DOCUMENTO_SIGILOSO_SECRETO",
    ];
    for secret in forbidden {
        assert!(
            !serialized.contains(secret),
            "sealed secret {secret} leaked into provider request!"
        );
    }
    assert!(serialized.contains(SEALED_PLACEHOLDER));

    // Also decrypt stored agent_runs, agent_messages, and agent_tool_calls and verify zero leakage.
    let runs = AgentRun::query().get().await?;
    for r in &runs {
        let ans = r.answer_encrypted.as_ref().map(|e| e.as_str()).unwrap_or("");
        for secret in forbidden {
            assert!(!ans.contains(secret), "sealed secret {secret} leaked into agent_runs");
        }
    }
    let messages = AgentMessageRecord::query().get().await?;
    for m in &messages {
        let content = m.content_encrypted.as_str();
        for secret in forbidden {
            assert!(
                !content.contains(secret),
                "sealed secret {secret} leaked into agent_messages"
            );
        }
    }
    let tool_calls = AgentToolCall::query().get().await?;
    assert_eq!(tool_calls.len(), 5);
    for tc in &tool_calls {
        assert_eq!(tc.outcome, "sealed_placeholder");
        let res_text = tc.result_encrypted.as_ref().map(|e| e.as_str()).unwrap_or("");
        for secret in forbidden {
            assert!(
                !res_text.contains(secret),
                "sealed secret {secret} leaked into agent_tool_calls"
            );
        }
    }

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
    let (mut firm, admin, _) = setup_firm_and_admin(&app).await?;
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

#[laravel::test]
async fn tools_enforce_policies_allowlist_and_case_visibility(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin(&app).await?;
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

#[laravel::test]
async fn semaphore_cap_time_budget_and_exact_citations_work(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin(&app).await?;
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

const ROTATION_PREVIOUS_KEY: &str = "test-only-old-key-for-agent-key!";

fn app_with_rotated_keys() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", ROTATION_PREVIOUS_KEY)
        .create()
}

#[laravel::test(app = app_with_rotated_keys)]
async fn append_only_trigger_blocks_plain_update_and_key_rotation_rewraps_all_five_tables(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin(&app).await?;

    let old_encrypter = laravel::crypt::Encrypter::new(ROTATION_PREVIOUS_KEY, laravel::crypt::Cipher::Aes256Cbc)?;
    let enc = |s: &str| old_encrypter.encrypt_string(s).unwrap();

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "temp".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "temp".to_string(),
        plan_json_encrypted: Some("[]".to_string()),
        answer_encrypted: Some("temp".to_string()),
        citations_json_encrypted: Some("{}".to_string()),
        token_budget: 1000,
        tokens_used: 10,
    })
    .await?;
    let subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "temp".to_string(),
        output_encrypted: Some("temp".to_string()),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    let msg = create!(AgentMessageRecord {
        firm_id: firm.id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: Some(subtask.id),
        role: "subagent".to_string(),
        content_encrypted: "temp".to_string(),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    let tc = create!(AgentToolCall {
        firm_id: firm.id,
        run_id: run.id,
        subtask_id: subtask.id,
        tool_name: "get_case_summary".to_string(),
        argument_ids_json: "{}".to_string(),
        outcome: "ok".to_string(),
        result_encrypted: Some("temp".to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;

    let s_old = enc("Título antigo");
    let r_p_old = enc("Prompt antigo");
    let r_a_old = enc("Resposta antiga");
    let st_o_old = enc("Objetivo antigo");
    let st_out_old = enc("Saída antiga");
    let m_old = enc("Mensagem antiga");
    let tc_old = enc("{\"ok\":true}");
    let s_id = session.id;
    let r_id = run.id;
    let st_id = subtask.id;
    let m_id = msg.id;
    let tc_id = tc.id;

    db::query!("UPDATE agent_sessions SET title_encrypted = {s_old} WHERE id = {s_id}")
        .update()
        .await?;
    db::query!("UPDATE agent_runs SET prompt_encrypted = {r_p_old}, answer_encrypted = {r_a_old} WHERE id = {r_id}")
        .update()
        .await?;
    db::query!(
        "UPDATE agent_subtasks SET objective_encrypted = {st_o_old}, output_encrypted = {st_out_old} WHERE id = {st_id}"
    )
    .update()
    .await?;
    db::query!("UPDATE agent_messages SET content_encrypted = {m_old} WHERE id = {m_id}")
        .update()
        .await?;
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.agent_key_rotation', 'on', true)")
            .select_one()
            .await?;
        tx.query("UPDATE agent_tool_calls SET result_encrypted = $1 WHERE id = $2")
            .bind(&tc_old)
            .bind(tc_id)
            .update()
            .await?;
        tx.query("SELECT set_config('actaz.agent_key_rotation', 'off', true)")
            .select_one()
            .await?;
        Ok(())
    })
    .await?;

    // Plain UPDATE on agent_tool_calls (without GUC) MUST be rejected by the trigger.
    assert!(
        db::query!("UPDATE agent_tool_calls SET result_encrypted = 'tampered' WHERE id = {tc_id}")
            .update()
            .await
            .is_err()
    );

    Box::pin(app.command("sealed:rotate-keys").into_future())
        .await
        .assert_successful();

    let s_after = AgentSession::find_or_fail(s_id).await?;
    assert!(!s_after.title_encrypted.uses_previous_key());
    assert_eq!(s_after.title_encrypted.as_str(), "Título antigo");

    let r_after = AgentRun::find_or_fail(r_id).await?;
    assert!(!r_after.prompt_encrypted.uses_previous_key());
    assert_eq!(r_after.prompt_encrypted.as_str(), "Prompt antigo");
    assert!(!r_after.answer_encrypted.as_ref().unwrap().uses_previous_key());
    assert_eq!(r_after.answer_encrypted.as_ref().unwrap().as_str(), "Resposta antiga");

    let st_after = AgentSubtask::find_or_fail(st_id).await?;
    assert!(!st_after.objective_encrypted.uses_previous_key());
    assert_eq!(st_after.objective_encrypted.as_str(), "Objetivo antigo");
    assert!(!st_after.output_encrypted.as_ref().unwrap().uses_previous_key());
    assert_eq!(st_after.output_encrypted.as_ref().unwrap().as_str(), "Saída antiga");

    let m_after = AgentMessageRecord::find_or_fail(m_id).await?;
    assert!(!m_after.content_encrypted.uses_previous_key());
    assert_eq!(m_after.content_encrypted.as_str(), "Mensagem antiga");

    let tc_after = AgentToolCall::find_or_fail(tc_id).await?;
    assert!(!tc_after.result_encrypted.as_ref().unwrap().uses_previous_key());
    assert_eq!(tc_after.result_encrypted.as_ref().unwrap().as_str(), "{\"ok\":true}");

    Ok(())
}

#[laravel::test]
async fn retention_and_member_removal_scrub_agent_payloads_while_keeping_tool_audit(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, admin_profile) = setup_firm_and_admin(&app).await?;
    let archived_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Arquivado".to_string(),
        status: "archived".to_string(),
        closed_on: Some(civil::date(2020, 1, 1)),
    })
    .await?;

    let member_user = create!(User::factory() {}).await?;
    let membership = create!(FirmUser {
        firm_id: firm.id,
        user_id: member_user.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let case_session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(archived_case.id),
        title_encrypted: "Sessão Arquivada".to_string(),
    })
    .await?;
    let case_run = create!(AgentRun {
        firm_id: firm.id,
        session_id: case_session.id,
        user_id: admin.id,
        legal_case_id: Some(archived_case.id),
        status: "completed".to_string(),
        prompt_encrypted: "Prompt Arquivado".to_string(),
        plan_json_encrypted: Some("[]".to_string()),
        answer_encrypted: Some("Resposta Arquivada".to_string()),
        citations_json_encrypted: Some("{}".to_string()),
        token_budget: 1000,
        tokens_used: 10,
    })
    .await?;
    let case_subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: case_run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Objetivo Arquivado".to_string(),
        output_encrypted: Some("Saída Arquivada".to_string()),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    let case_msg = create!(AgentMessageRecord {
        firm_id: firm.id,
        session_id: case_session.id,
        run_id: case_run.id,
        subtask_id: Some(case_subtask.id),
        role: "synthesiser".to_string(),
        content_encrypted: "Mensagem Arquivada".to_string(),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    let case_tc = create!(AgentToolCall {
        firm_id: firm.id,
        run_id: case_run.id,
        subtask_id: case_subtask.id,
        tool_name: "get_case_summary".to_string(),
        argument_ids_json: json!({ "legal_case_id": archived_case.id }).to_string(),
        outcome: "ok".to_string(),
        result_encrypted: Some("{\"excerpt\":\"caso\"}".to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;

    let member_session = create!(AgentSession {
        firm_id: firm.id,
        user_id: member_user.id,
        legal_case_id: None,
        title_encrypted: "Sessão Membro".to_string(),
    })
    .await?;
    let member_run = create!(AgentRun {
        firm_id: firm.id,
        session_id: member_session.id,
        user_id: member_user.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Prompt Membro".to_string(),
        answer_encrypted: Some("Resposta Membro".to_string()),
        token_budget: 1000,
        tokens_used: 10,
    })
    .await?;
    let member_subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: member_run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Objetivo Membro".to_string(),
        output_encrypted: Some("Saída Membro".to_string()),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    let member_tc = create!(AgentToolCall {
        firm_id: firm.id,
        run_id: member_run.id,
        subtask_id: member_subtask.id,
        tool_name: "get_case_summary".to_string(),
        argument_ids_json: "{}".to_string(),
        outcome: "ok".to_string(),
        result_encrypted: Some("{\"excerpt\":\"membro\"}".to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;

    Box::pin(app::services::retention::purge_case(
        civil::date(2026, 12, 5),
        &archived_case,
    ))
    .await?;

    assert_eq!(
        AgentSession::find_or_fail(case_session.id)
            .await?
            .title_encrypted
            .as_str(),
        "[eliminado]"
    );
    let purged_run = AgentRun::find_or_fail(case_run.id).await?;
    assert_eq!(purged_run.prompt_encrypted.as_str(), "[eliminado]");
    assert!(purged_run.answer_encrypted.is_none());
    assert!(purged_run.plan_json_encrypted.is_none());
    assert!(purged_run.citations_json_encrypted.is_none());
    let purged_subtask = AgentSubtask::find_or_fail(case_subtask.id).await?;
    assert_eq!(purged_subtask.objective_encrypted.as_str(), "[eliminado]");
    assert!(purged_subtask.output_encrypted.is_none());
    assert_eq!(
        AgentMessageRecord::find_or_fail(case_msg.id)
            .await?
            .content_encrypted
            .as_str(),
        "[eliminado]"
    );
    let purged_tc = AgentToolCall::find_or_fail(case_tc.id).await?;
    assert_eq!(purged_tc.tool_name, "get_case_summary");
    assert!(purged_tc.result_encrypted.is_none());

    Box::pin(app::services::member_removal::remove(&membership)).await?;
    assert_eq!(
        AgentSession::find_or_fail(member_session.id)
            .await?
            .title_encrypted
            .as_str(),
        "[removido]"
    );
    let removed_run = AgentRun::find_or_fail(member_run.id).await?;
    assert_eq!(removed_run.prompt_encrypted.as_str(), "[removido]");
    assert!(removed_run.answer_encrypted.is_none());
    let removed_tc = AgentToolCall::find_or_fail(member_tc.id).await?;
    assert_eq!(removed_tc.tool_name, "get_case_summary");
    assert!(removed_tc.result_encrypted.is_none());

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn buscar_documentos_respects_permissions_excludes_sealed_and_cites_sources(
    app: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin(&app).await?;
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

#[laravel::test]
async fn audit_view_permissions_access_logging_and_cross_firm_isolation(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin(&app).await?;
    let owner = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("autonomo");
    let other_user = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("collaborator");

    let use_perm = Permission::query()
        .filter(Permission::key.eq("agentes.usar"))
        .first()
        .await?
        .expect("agentes.usar");
    let owner_membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm.id) & FirmUser::user_id.eq(owner.id))
        .first()
        .await?
        .expect("owner membership");
    create!(ProfilePermission {
        profile_id: owner_membership.profile_id,
        permission_id: use_perm.id,
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: owner.id,
        legal_case_id: None,
        title_encrypted: "Pergunta sigilosa do proprietário".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: owner.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Prompt confidencial do dono".to_string(),
        plan_json_encrypted: Some(
            serde_json::json!([{"agent_type":"processo","objective":"Objetivo confidencial do dono"}]).to_string(),
        ),
        answer_encrypted: Some("Resposta confidencial [sem fonte vinculada]".to_string()),
        citations_json_encrypted: Some(
            serde_json::json!({
                "citations": [{
                    "ref_key": "documento:99",
                    "kind": "documento",
                    "id": 99,
                    "label": "Título confidencial do documento",
                    "href": "/erp/juridico/documentos"
                }],
                "has_uncited_claims": false,
                "fabricated_citations": []
            })
            .to_string(),
        ),
        token_budget: 10_000,
        tokens_used: 42,
    })
    .await?;
    let audit_subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Objetivo confidencial do dono".to_string(),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    create!(AgentToolCall {
        firm_id: firm.id,
        run_id: run.id,
        subtask_id: audit_subtask.id,
        tool_name: "buscar_documentos".to_string(),
        argument_ids_json: "{}".to_string(),
        cited_refs_json: Some(r#"["documento:99"]"#.to_string()),
        outcome: "ok".to_string(),
        result_encrypted: None::<String>,
        created_at: laravel::now().timestamp(),
    })
    .await?;

    let audit_url = format!("/erp/juridico/agentes/{}/auditoria", session.id);
    let json_url = format!("/erp/juridico/agentes/{}/runs/{}/auditoria.json", session.id, run.id);
    let csv_url = format!("/erp/juridico/agentes/{}/runs/{}/auditoria.csv", session.id, run.id);

    // Owner sees own audit view with private, no-store cache-control.
    app.get(&audit_url)
        .acting_as(&owner)
        .await
        .assert_status(200)
        .assert_header("cache-control", "private, no-store");

    // Other user in same firm without `agentes.auditar` gets 404 on audit view and exports.
    app.get(&audit_url).acting_as(&other_user).await.assert_status(404);
    app.get(&json_url).acting_as(&other_user).await.assert_status(404);
    app.get(&csv_url).acting_as(&other_user).await.assert_status(404);

    // Admin (has `agentes.auditar`) sees other user's session audit view and access is logged (IDs only).
    // Non-owner HTML/Inertia payload must NOT leak prompt, answer, or plan objectives (A2).
    let audit_html = app
        .get(&audit_url)
        .acting_as(&admin)
        .await
        .assert_status(200)
        .assert_header("cache-control", "private, no-store")
        .text();
    assert!(!audit_html.contains("Prompt confidencial"));
    assert!(!audit_html.contains("Resposta confidencial"));
    assert!(!audit_html.contains("Objetivo confidencial"));
    assert!(!audit_html.contains("Título confidencial do documento"));
    assert!(audit_html.contains("documento:99"));

    let logs = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(firm.id)
                & ActivityLog::user_id.eq(admin.id)
                & ActivityLog::action.eq("agent_session.audit_viewed")
                & ActivityLog::subject_id.eq(session.id),
        )
        .get()
        .await?;
    assert_eq!(logs.len(), 1);
    let meta_str = logs[0].metadata.to_string();
    assert!(!meta_str.contains("Prompt confidencial"));
    assert!(!meta_str.contains("Resposta confidencial"));
    assert_eq!(logs[0].metadata["session_id"], session.id);
    assert_eq!(logs[0].metadata["session_user_id"], owner.id);

    // Cross-firm user (even with Administrator role in another firm) gets 404.
    let other_firm = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio-audit",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let outsider = create!(User::factory() {
        name: "Auditor Externo",
        email: "externo@outro.test",
    })
    .await?;
    create!(FirmUser {
        firm_id: other_firm.id,
        user_id: outsider.id,
        profile_id: admin_profile.id,
    })
    .await?;
    app.get(&audit_url).acting_as(&outsider).await.assert_status(404);
    app.get(&json_url).acting_as(&outsider).await.assert_status(404);
    app.get(&csv_url).acting_as(&outsider).await.assert_status(404);

    Ok(())
}

#[laravel::test]
async fn audit_exports_respect_ownership_and_csv_escaping(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin(&app).await?;
    let owner = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("autonomo");

    let use_perm = Permission::query()
        .filter(Permission::key.eq("agentes.usar"))
        .first()
        .await?
        .expect("agentes.usar");
    let owner_membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm.id) & FirmUser::user_id.eq(owner.id))
        .first()
        .await?
        .expect("owner membership");
    create!(ProfilePermission {
        profile_id: owner_membership.profile_id,
        permission_id: use_perm.id,
    })
    .await?;

    let case_row = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Ação de Cobrança",
        responsible_user_id: Some(owner.id),
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: owner.id,
        legal_case_id: Some(case_row.id),
        title_encrypted: "Sessão Export".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: owner.id,
        legal_case_id: Some(case_row.id),
        status: "completed".to_string(),
        prompt_encrypted: "SEGREDO_PROMPT_DONO".to_string(),
        answer_encrypted: Some(format!("SEGREDO_RESPOSTA_DONO [processo:{}]", case_row.id)),
        citations_json_encrypted: Some(
            json!({
                "citations": [{
                    "ref_key": format!("processo:{}", case_row.id),
                    "kind": "processo",
                    "id": case_row.id,
                    "label": "Processo",
                    "href": format!("/erp/juridico/cases/{}", case_row.id),
                }],
                "has_uncited_claims": false,
                "fabricated_citations": []
            })
            .to_string(),
        ),
        token_budget: 10_000,
        tokens_used: 150,
    })
    .await?;
    let subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Ler caso".to_string(),
        steps_used: 1,
        tokens_used: 50,
    })
    .await?;
    create!(AgentMessageRecord {
        firm_id: firm.id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: Some(subtask.id),
        role: "subagent".to_string(),
        content_encrypted: "ok".to_string(),
        provider: Some("fake".to_string()),
        model: Some("=formula-model".to_string()),
        tier: Some("fast".to_string()),
        finish_reason: Some("completed".to_string()),
        total_tokens: Some(50),
        latency_ms: Some(12),
        request_id: Some("req-export-1".to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    let tc = create!(AgentToolCall {
        firm_id: firm.id,
        run_id: run.id,
        subtask_id: subtask.id,
        tool_name: "get_case_summary".to_string(),
        argument_ids_json: json!({ "legal_case_id": case_row.id }).to_string(),
        cited_refs_json: Some(json!([format!("processo:{}", case_row.id)]).to_string()),
        outcome: "ok".to_string(),
        result_encrypted: Some("{}".to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    create!(AgentToolCallCase {
        firm_id: firm.id,
        tool_call_id: tc.id,
        run_id: run.id,
        legal_case_id: case_row.id,
        created_at: laravel::now().timestamp(),
    })
    .await?;

    let json_url = format!("/erp/juridico/agentes/{}/runs/{}/auditoria.json", session.id, run.id);
    let csv_url = format!("/erp/juridico/agentes/{}/runs/{}/auditoria.csv", session.id, run.id);

    // Owner JSON includes decrypted prompt and answer.
    let owner_json = app.get(&json_url).acting_as(&owner).await;
    owner_json
        .assert_status(200)
        .assert_header("cache-control", "private, no-store");
    let owner_body = owner_json.text().to_owned();
    assert!(owner_body.contains("SEGREDO_PROMPT_DONO"));
    assert!(owner_body.contains("SEGREDO_RESPOSTA_DONO"));
    assert!(owner_body.contains("\"tier\": \"fast\""));
    assert!(owner_body.contains("\"latency_ms\": 12"));

    // Non-owner auditor JSON omits prompt and answer, and logs export.
    let auditor_json = app.get(&json_url).acting_as(&admin).await;
    auditor_json
        .assert_status(200)
        .assert_header("cache-control", "private, no-store");
    let auditor_body = auditor_json.text().to_owned();
    assert!(!auditor_body.contains("SEGREDO_PROMPT_DONO"));
    assert!(!auditor_body.contains("SEGREDO_RESPOSTA_DONO"));
    assert!(auditor_body.contains("req-export-1"));
    assert!(auditor_body.contains(&format!("processo:{}", case_row.id)));

    // Non-owner auditor CSV omits prompt and answer, and logs export too.
    let auditor_csv = app.get(&csv_url).acting_as(&admin).await;
    auditor_csv
        .assert_status(200)
        .assert_header("cache-control", "private, no-store");

    let export_logs = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(firm.id)
                & ActivityLog::user_id.eq(admin.id)
                & ActivityLog::action.eq("agent_run.audit_exported")
                & ActivityLog::subject_id.eq(run.id),
        )
        .order_by(ActivityLog::id.asc())
        .get()
        .await?;
    assert_eq!(export_logs.len(), 2);
    let mut formats: Vec<String> = export_logs
        .iter()
        .filter_map(|l| l.metadata["format"].as_str().map(str::to_string))
        .collect();
    formats.sort();
    assert_eq!(formats, vec!["csv".to_string(), "json".to_string()]);
    for log in &export_logs {
        let meta = log.metadata.to_string();
        assert!(!meta.contains("SEGREDO_PROMPT_DONO"));
        assert!(!meta.contains("SEGREDO_RESPOSTA_DONO"));
        assert_eq!(log.metadata["session_id"], session.id);
        assert_eq!(log.metadata["session_user_id"], owner.id);
        assert_eq!(log.metadata["run_id"], run.id);
    }

    // CSV never includes prompt or answer even for owner, and escapes leading '=' formula chars.
    let owner_csv = app.get(&csv_url).acting_as(&owner).await;
    owner_csv
        .assert_status(200)
        .assert_header("cache-control", "private, no-store");
    let csv_body = owner_csv.text().to_owned();
    assert!(!csv_body.contains("SEGREDO_PROMPT_DONO"));
    assert!(!csv_body.contains("SEGREDO_RESPOSTA_DONO"));
    assert!(csv_body.contains("\"'=formula-model\""));
    assert!(csv_body.contains(&format!("processo:{}", case_row.id)));

    Ok(())
}

#[laravel::test]
async fn erasure_and_sealing_scrub_runs_that_touched_case_via_tool_calls(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin(&app).await?;

    // 1. Sealing a case scrubs an unlinked run (`legal_case_id = None`) that touched it via tool call.
    let mut case_to_seal = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Processo Para Sigilo Posterior",
        responsible_user_id: Some(admin.id),
    })
    .await?;

    let unlinked_session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "Sessão geral sem processo vinculado".to_string(),
    })
    .await?;
    let unlinked_run = create!(AgentRun {
        firm_id: firm.id,
        session_id: unlinked_session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Resuma o processo citado".to_string(),
        answer_encrypted: Some(format!("Resumo [processo:{}]", case_to_seal.id)),
        token_budget: 10_000,
        tokens_used: 30,
    })
    .await?;
    let unlinked_subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: unlinked_run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Consultar processo".to_string(),
        output_encrypted: Some("Dados do processo".to_string()),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    let unlinked_msg = create!(AgentMessageRecord {
        firm_id: firm.id,
        session_id: unlinked_session.id,
        run_id: unlinked_run.id,
        subtask_id: Some(unlinked_subtask.id),
        role: "subagent".to_string(),
        content_encrypted: "Conteúdo antes do sigilo".to_string(),
        created_at: laravel::now().timestamp(),
    })
    .await?;

    let provider = FakeLlmProvider;
    execute_tool(
        &admin,
        firm.id,
        unlinked_run.id,
        unlinked_subtask.id,
        SubagentType::Processo,
        None,
        &provider,
        "gemini-embedding-001",
        &ToolCall {
            id: "seal-tc-1".to_string(),
            name: "get_case_summary".to_string(),
            arguments: json!({ "legal_case_id": case_to_seal.id }),
        },
    )
    .await?;

    let linked_rows = AgentToolCallCase::query()
        .filter(AgentToolCallCase::run_id.eq(unlinked_run.id) & AgentToolCallCase::legal_case_id.eq(case_to_seal.id))
        .get()
        .await?;
    assert_eq!(linked_rows.len(), 1);

    let cid = case_to_seal.id;
    let rid = unlinked_run.id;
    let plain_update_case_link =
        db::query!("UPDATE agent_tool_call_cases SET legal_case_id = {cid} WHERE run_id = {rid}")
            .update()
            .await;
    assert!(
        plain_update_case_link.is_err(),
        "agent_tool_call_cases must reject plain UPDATE via append-only trigger"
    );

    let text_before_seal = case_to_seal.text();
    case_to_seal.write_text(text_before_seal, true).await?;

    let sealed_run = AgentRun::find_or_fail(unlinked_run.id).await?;
    assert_eq!(sealed_run.prompt_encrypted.as_str(), "[sigiloso]");
    assert!(sealed_run.answer_encrypted.is_none());
    let sealed_msg = AgentMessageRecord::find_or_fail(unlinked_msg.id).await?;
    assert_eq!(sealed_msg.content_encrypted.as_str(), "[sigiloso]");
    let sealed_session = AgentSession::find_or_fail(unlinked_session.id).await?;
    assert_eq!(sealed_session.title_encrypted.as_str(), "[sigiloso]");
    let sealed_tcs = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(unlinked_run.id))
        .get()
        .await?;
    assert_eq!(sealed_tcs.len(), 1);
    assert!(sealed_tcs[0].result_encrypted.is_none());

    // 2. Case erasure (`retention::purge_case`) also scrubs unlinked runs that touched the case via tool calls.
    let archived_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Processo Arquivado Para Eliminação",
        status: "archived",
        closed_on: Some(civil::date(2019, 1, 10)),
        responsible_user_id: Some(admin.id),
    })
    .await?;
    let erase_session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "Sessão geral que tocou processo arquivado".to_string(),
    })
    .await?;
    let erase_run = create!(AgentRun {
        firm_id: firm.id,
        session_id: erase_session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Prompt do processo arquivado".to_string(),
        answer_encrypted: Some("Resposta do processo arquivado".to_string()),
        token_budget: 10_000,
        tokens_used: 25,
    })
    .await?;
    let erase_subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: erase_run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Ler arquivado".to_string(),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    execute_tool(
        &admin,
        firm.id,
        erase_run.id,
        erase_subtask.id,
        SubagentType::Processo,
        None,
        &provider,
        "gemini-embedding-001",
        &ToolCall {
            id: "erase-tc-1".to_string(),
            name: "get_case_summary".to_string(),
            arguments: json!({ "legal_case_id": archived_case.id }),
        },
    )
    .await?;

    app::services::retention::purge_case(civil::date(2026, 12, 5), &archived_case).await?;

    let purged_run = AgentRun::find_or_fail(erase_run.id).await?;
    assert_eq!(purged_run.prompt_encrypted.as_str(), "[eliminado]");
    assert!(purged_run.answer_encrypted.is_none());
    let purged_tcs = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(erase_run.id))
        .get()
        .await?;
    assert_eq!(purged_tcs.len(), 1);
    assert!(purged_tcs[0].result_encrypted.is_none());

    Ok(())
}

#[laravel::test]
async fn fabricated_citations_are_flagged_in_run_and_audit(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin(&app).await?;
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
    let (firm, admin, _) = setup_firm_and_admin(&app).await?;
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

#[laravel::test(app = app_with_gemini)]
async fn plan_review_edit_reorder_approve_and_stale_revision_guard(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _profile) = setup_firm_and_admin(&app).await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

    // Turn off auto-run (default behavior for #53).
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.erp_ai_auto_run_read_only = false;
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;

    let provider = Arc::new(ScriptedProvider::new([
        completion(
            &json!({
                "subtasks": [
                    { "agent_type": "processo", "objective": "Objetivo original 1" },
                    { "agent_type": "prazos", "objective": "Objetivo original 2" }
                ]
            })
            .to_string(),
            vec![],
            40,
            "plan-orch-1",
        ),
        // Subtask 1 (after reorder + edit: prazos first)
        completion("Prazos verificados [sem fonte vinculada]", vec![], 20, "sub-1"),
        // Subtask 2 (processo second)
        completion("Processo verificado [sem fonte vinculada]", vec![], 20, "sub-2"),
        // Subtask 3 (added documentos)
        completion("Documentos verificados [sem fonte vinculada]", vec![], 20, "sub-3"),
        // Synthesiser
        completion("Síntese final [sem fonte vinculada]", vec![], 30, "synth-1"),
    ]));
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    // 1. Creating a session pauses at `aguardando_aprovacao` with zero subtask calls.
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Analise o caso completo" }))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let session = AgentSession::query()
        .filter(AgentSession::firm_id.eq(firm.id) & AgentSession::user_id.eq(admin.id))
        .order_by(AgentSession::id.desc())
        .first()
        .await?
        .expect("session created");
    let run = AgentRun::query()
        .filter(AgentRun::firm_id.eq(firm.id) & AgentRun::session_id.eq(session.id))
        .first()
        .await?
        .expect("run created");

    assert_eq!(run.status, "aguardando_aprovacao");
    assert_eq!(run.plan_revision, 1);
    assert_eq!(
        provider.requests().len(),
        1,
        "only orchestrator may run before approval"
    );
    assert_eq!(
        AgentSubtask::query()
            .filter(AgentSubtask::run_id.eq(run.id))
            .count()
            .await?,
        0
    );

    // 2. Stale revision on edit is rejected with pt-BR message.
    app.put(format!("/erp/juridico/agentes/{}/runs/{}/plan", session.id, run.id))
        .json(json!({
            "plan_revision": 0,
            "subtasks": [{ "agent_type": "processo", "objective": "Alteração obsoleta" }]
        }))
        .acting_as(&admin)
        .await
        .assert_unprocessable();
    let unchanged_run = AgentRun::find(run.id).await?.unwrap();
    assert_eq!(unchanged_run.plan_revision, 1);

    // 3. Valid edit (reorder, edit objective, add subtask) bumps revision to 2 and records audit.
    app.put(format!("/erp/juridico/agentes/{}/runs/{}/plan", session.id, run.id))
        .json(json!({
            "plan_revision": 1,
            "subtasks": [
                { "agent_type": "prazos", "objective": "Objetivo editado prazos" },
                { "agent_type": "processo", "objective": "Objetivo editado processo" },
                { "agent_type": "documentos", "objective": "Objetivo adicionado documentos" }
            ]
        }))
        .acting_as(&admin)
        .await
        .assert_redirect();
    let edited_run = AgentRun::find(run.id).await?.unwrap();
    assert_eq!(edited_run.plan_revision, 2);

    // 4. Stale approval (revision 1) is rejected and does not run.
    app.post(format!(
        "/erp/juridico/agentes/{}/runs/{}/plan/aprovar",
        session.id, run.id
    ))
    .json(json!({ "plan_revision": 1 }))
    .acting_as(&admin)
    .await
    .assert_unprocessable();
    assert_eq!(provider.requests().len(), 1, "stale approval must not run subtasks");

    // 5. Valid approval (revision 2) runs the edited plan.
    app.post(format!(
        "/erp/juridico/agentes/{}/runs/{}/plan/aprovar",
        session.id, run.id
    ))
    .json(json!({ "plan_revision": 2 }))
    .acting_as(&admin)
    .await
    .assert_redirect();

    let completed_run = AgentRun::find(run.id).await?.unwrap();
    assert_eq!(completed_run.status, "completed");
    assert_eq!(completed_run.plan_revision, 3);
    assert_eq!(completed_run.plan_approved_by_id, Some(admin.id));

    let subtasks = AgentSubtask::query()
        .filter(AgentSubtask::run_id.eq(run.id))
        .order_by(AgentSubtask::id.asc())
        .get()
        .await?;
    assert_eq!(subtasks.len(), 3);
    assert_eq!(subtasks[0].agent_type, "prazos");
    assert_eq!(subtasks[0].objective_encrypted.as_str(), "Objetivo editado prazos");
    assert_eq!(subtasks[1].agent_type, "processo");
    assert_eq!(subtasks[2].agent_type, "documentos");

    let revisions = AgentPlanRevision::query()
        .filter(AgentPlanRevision::run_id.eq(run.id))
        .order_by(AgentPlanRevision::id.asc())
        .get()
        .await?;
    assert_eq!(revisions.len(), 3);
    assert_eq!(revisions[0].action, "planned");
    assert_eq!(revisions[1].action, "edited");
    assert_eq!(revisions[2].action, "approved");

    // 6. Cancel flow on a new run.
    let cancel_provider = Arc::new(ScriptedProvider::new([completion(
        &json!({ "subtasks": [{ "agent_type": "processo", "objective": "Checar" }] }).to_string(),
        vec![],
        25,
        "cancel-orch",
    )]));
    app.swap(RuntimeLlmOverride(Some(cancel_provider.clone())));
    app.post(format!("/erp/juridico/agentes/{}/runs", session.id))
        .json(json!({ "prompt": "Segunda consulta para cancelar" }))
        .acting_as(&admin)
        .await
        .assert_redirect();
    let second_run = AgentRun::query()
        .filter(AgentRun::session_id.eq(session.id))
        .order_by(AgentRun::id.desc())
        .first()
        .await?
        .unwrap();
    assert_eq!(second_run.status, "aguardando_aprovacao");

    app.post(format!(
        "/erp/juridico/agentes/{}/runs/{}/plan/cancelar",
        session.id, second_run.id
    ))
    .json(json!({ "plan_revision": 1 }))
    .acting_as(&admin)
    .await
    .assert_redirect();
    let cancelled_run = AgentRun::find(second_run.id).await?.unwrap();
    assert_eq!(cancelled_run.status, "cancelled");
    assert_eq!(cancelled_run.plan_cancelled_by_id, Some(admin.id));
    assert_eq!(cancel_provider.requests().len(), 1);

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn plan_review_cross_user_cross_firm_404_and_auto_run_setting(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, admin_profile) = setup_firm_and_admin(&app).await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.erp_ai_auto_run_read_only = false;
    update!(firm {
        public_site_identity: Some(identity.clone())
    })
    .await?;

    let peer = create!(User::factory() { name: "Colega".to_string() }).await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: peer.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let other_firm = create!(Firm::factory() {}).await?;
    let outsider = create!(User::factory() { name: "Externo".to_string() }).await?;
    create!(FirmUser {
        firm_id: other_firm.id,
        user_id: outsider.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "Sessão privada".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "aguardando_aprovacao".to_string(),
        prompt_encrypted: "Teste".to_string(),
        plan_json_encrypted: Some(json!([{ "agent_type": "processo", "objective": "Ler" }]).to_string(),),
        plan_revision: 1,
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;

    for actor in [&peer, &outsider] {
        Box::pin(
            app.put(format!("/erp/juridico/agentes/{}/runs/{}/plan", session.id, run.id))
                .json(json!({
                    "plan_revision": 1,
                    "subtasks": [{ "agent_type": "processo", "objective": "Invasão" }]
                }))
                .acting_as(actor)
                .into_future(),
        )
        .await
        .assert_not_found();

        Box::pin(
            app.post(format!(
                "/erp/juridico/agentes/{}/runs/{}/plan/aprovar",
                session.id, run.id
            ))
            .json(json!({ "plan_revision": 1 }))
            .acting_as(actor)
            .into_future(),
        )
        .await
        .assert_not_found();

        Box::pin(
            app.post(format!(
                "/erp/juridico/agentes/{}/runs/{}/plan/cancelar",
                session.id, run.id
            ))
            .json(json!({ "plan_revision": 1 }))
            .acting_as(actor)
            .into_future(),
        )
        .await
        .assert_not_found();
    }

    // Non-admin user cannot change auto-run firm setting.
    let collab = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded collaborator");
    Box::pin(
        app.post(format!("/adm/site-identity/{}/erp-ai-auto-run", firm.id))
            .json(json!({
                "action": "enable",
                "transfer_settings_revision": identity.transfer_settings_revision
            }))
            .acting_as(&collab)
            .into_future(),
    )
    .await
    .assert_forbidden();

    // Enabling without explicit confirmation is rejected (422).
    Box::pin(
        app.post(format!("/adm/site-identity/{}/erp-ai-auto-run", firm.id))
            .json(json!({
                "action": "enable",
                "transfer_settings_revision": identity.transfer_settings_revision
            }))
            .acting_as(&admin)
            .into_future(),
    )
    .await
    .assert_unprocessable();

    // Admin enables auto-run with valid revision and explicit confirmation.
    Box::pin(
        app.post(format!("/adm/site-identity/{}/erp-ai-auto-run", firm.id))
            .json(json!({
                "action": "enable",
                "confirmed": true,
                "transfer_settings_revision": identity.transfer_settings_revision
            }))
            .acting_as(&admin)
            .into_future(),
    )
    .await
    .assert_redirect();

    let updated_firm = Firm::find(firm.id).await?.unwrap();
    let updated_identity = updated_firm.public_site_identity.unwrap();
    assert!(updated_identity.erp_ai_auto_run_read_only);
    assert!(updated_identity.erp_ai_auto_run_confirmed_on.is_some());
    assert_eq!(updated_identity.erp_ai_auto_run_confirmed_by, Some(admin.id));

    // Now a new run executes immediately in strictly read-only mode (no propose_* tools offered or accepted).
    let open_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Auto Run".to_string(),
    })
    .await?;
    let provider = Arc::new(ScriptedProvider::new([
        completion(
            &json!({ "subtasks": [{ "agent_type": "processo", "objective": "Ler" }] }).to_string(),
            vec![],
            20,
            "auto-orch",
        ),
        // Even if the model tries to invoke `propose_case_task`, it is rejected server-side.
        completion(
            "",
            vec![ToolCall {
                id: "tc-prop".to_string(),
                name: "propose_case_task".to_string(),
                arguments: json!({ "legal_case_id": open_case.id, "title": "Não criar" }),
            }],
            20,
            "auto-sub-1",
        ),
        completion("Ok [sem fonte vinculada]", vec![], 20, "auto-sub-2"),
        completion("Resposta [sem fonte vinculada]", vec![], 20, "auto-synth"),
    ]));
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    Box::pin(
        app.post(format!("/erp/juridico/agentes/{}/runs", session.id))
            .json(json!({ "prompt": "Execução automática" }))
            .acting_as(&admin)
            .into_future(),
    )
    .await
    .assert_redirect();
    let mut latest = AgentRun::query()
        .filter(AgentRun::session_id.eq(session.id))
        .order_by(AgentRun::id.desc())
        .first()
        .await?
        .unwrap();
    assert_eq!(latest.status, "completed");
    assert!(latest.plan_auto_approved);

    // Verify `propose_*` tools were omitted from subagent tool definitions and server-side denied.
    let sub_requests: Vec<_> = provider
        .requests()
        .into_iter()
        .filter(|r| !r.tools.is_empty())
        .collect();
    assert!(!sub_requests.is_empty());
    for req in sub_requests {
        assert!(
            req.tools.iter().all(|t| !t.name.starts_with("propose_")),
            "auto-run must omit propose_* tools from model"
        );
    }
    assert_eq!(
        AgentProposal::query()
            .filter(AgentProposal::run_id.eq(latest.id))
            .count()
            .await?,
        0
    );
    let denied_call = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(latest.id) & AgentToolCall::tool_name.eq("propose_case_task"))
        .first()
        .await?
        .expect("denied tool call logged");
    assert_eq!(denied_call.outcome, "denied");

    // Re-executing an auto-approved run put back to `queued` still omits `propose_*` tools and denies proposals.
    update!(latest {
        status: "queued".to_string(),
    })
    .await?;
    let retry_provider = Arc::new(ScriptedProvider::new([
        completion(
            "",
            vec![ToolCall {
                id: "retry-prop".to_string(),
                name: "propose_case_task".to_string(),
                arguments: json!({ "legal_case_id": open_case.id, "title": "Não criar no retry" }),
            }],
            20,
            "retry-sub-1",
        ),
        completion("Ok [sem fonte vinculada]", vec![], 20, "retry-sub-2"),
        completion("Resposta retry [sem fonte vinculada]", vec![], 20, "retry-synth"),
    ]));
    let retried = execute_run_with_budgets(
        retry_provider.as_ref(),
        &admin,
        latest.clone(),
        RuntimeBudgets::default(),
    )
    .await?;
    assert_eq!(retried.status, "completed");
    for req in retry_provider.requests().into_iter().filter(|r| !r.tools.is_empty()) {
        assert!(
            req.tools.iter().all(|t| !t.name.starts_with("propose_")),
            "re-executed auto-run must still omit propose_* tools"
        );
    }
    assert_eq!(
        AgentProposal::query()
            .filter(AgentProposal::run_id.eq(latest.id))
            .count()
            .await?,
        0
    );

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn proposals_enforce_policies_sealed_cases_idempotency_and_rejection(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _admin_profile) = setup_firm_and_admin(&app).await?;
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
async fn duplicate_job_after_plan_approval_executes_once(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin(&app).await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.erp_ai_auto_run_read_only = false;
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;

    let open_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Job Duplicado".to_string(),
    })
    .await?;

    let provider = Arc::new(ScriptedProvider::new([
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
                arguments: json!({ "legal_case_id": open_case.id, "title": "Tarefa única" }),
            }],
            20,
            "dup-sub-1",
        ),
        completion("Proposta criada [sem fonte vinculada]", vec![], 20, "dup-sub-2"),
        completion("Concluído [sem fonte vinculada]", vec![], 20, "dup-synth"),
    ]));
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Propor tarefa única", "legal_case_id": open_case.id }))
        .acting_as(&admin)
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

    app.post(format!(
        "/erp/juridico/agentes/{}/runs/{}/plan/aprovar",
        session.id, run.id
    ))
    .json(json!({ "plan_revision": 1 }))
    .acting_as(&admin)
    .await
    .assert_redirect();

    let calls_after_first = provider.requests().len();
    assert_eq!(
        AgentSubtask::query()
            .filter(AgentSubtask::run_id.eq(run.id))
            .count()
            .await?,
        1
    );
    assert_eq!(
        AgentProposal::query()
            .filter(AgentProposal::run_id.eq(run.id))
            .count()
            .await?,
        1
    );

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
    assert_eq!(
        AgentSubtask::query()
            .filter(AgentSubtask::run_id.eq(run.id))
            .count()
            .await?,
        1
    );
    assert_eq!(
        AgentProposal::query()
            .filter(AgentProposal::run_id.eq(run.id))
            .count()
            .await?,
        1
    );

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn case_erasure_scrubs_proposals_linked_directly_to_case_in_general_session(
    app: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin(&app).await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

    let old_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Arquivado Retenção".to_string(),
        status: "archived".to_string(),
        closed_on: Some(civil::date(2019, 1, 10)),
    })
    .await?;

    // General session and run (`legal_case_id: None`) that proposed an action for `old_case`.
    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "Sessão geral".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Propor para o caso".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Propor".to_string(),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    let proposal = create!(AgentProposal {
        firm_id: firm.id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: subtask.id,
        legal_case_id: Some(old_case.id),
        agent_type: "processo".to_string(),
        kind: "create_task".to_string(),
        status: "pending".to_string(),
        title_encrypted: "Título sensível do caso".to_string(),
        payload_encrypted: "{\"title\":\"Dados pessoais\"}".to_string(),
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;

    app::services::retention::purge_case(civil::date(2026, 12, 5), &old_case).await?;

    let scrubbed = AgentProposal::find(proposal.id).await?.unwrap();
    assert_eq!(scrubbed.title_encrypted.as_str(), "[eliminado]");
    assert_eq!(scrubbed.payload_encrypted.as_str(), "[eliminado]");

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn unlinked_rag_hit_records_source_touch_and_scrubs_run_on_source_delete(
    app: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin(&app).await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

    let now = laravel::now().timestamp();
    let mem = create!(FirmMemory {
        firm_id: firm.id,
        user_id: Some(admin.id),
        legal_case_id: None::<i64>,
        scope: app::models::firm_memory::SCOPE_FIRM.to_string(),
        status: app::models::firm_memory::STATUS_APPROVED.to_string(),
        title_encrypted: "Nota sem caso".to_string(),
        content_encrypted: "Segredo comercial sem processo vinculado.".to_string(),
        proposed_by_agent: None::<String>,
        approved_by_id: Some(admin.id),
        approved_at: Some(now),
        created_at: now,
        updated_at: now,
    })
    .await?;
    let provider_embed = app::services::agents::FakeLlmProvider;
    assert_eq!(
        app::services::rag::index_firm_memory(firm.id, mem.id, &provider_embed, "gemini-embedding-001", 1536).await?,
        1
    );

    let scripted = ScriptedProvider::new(vec![
        // Orchestrator
        completion(
            r#"{"subtasks":[{"agent_type":"processo","objective":"Buscar nota"}]}"#,
            vec![],
            20,
            "req-1",
        ),
        // Subtask calls buscar_documentos
        completion(
            "",
            vec![ToolCall {
                id: "tc-1".to_string(),
                name: "buscar_documentos".to_string(),
                arguments: serde_json::json!({
                    "query": "Segredo comercial sem processo vinculado.",
                    "source_types": ["firm_memory"]
                }),
            }],
            20,
            "req-2",
        ),
        // Subtask finishes
        completion(&format!("Encontrado [memoria:{}]", mem.id), vec![], 20, "req-3"),
        // Synthesiser
        completion(&format!("Resumo com citação [memoria:{}]", mem.id), vec![], 20, "req-4"),
    ]);

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None::<i64>,
        title_encrypted: "Sessão RAG sem caso".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None::<i64>,
        status: "queued".to_string(),
        prompt_encrypted: "Buscar segredo comercial".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;

    let finished = Box::pin(execute_run_with_budgets(
        &scripted,
        &admin,
        run,
        RuntimeBudgets::default(),
    ))
    .await?;
    assert_eq!(finished.status, "completed");

    let source_touches: i64 = db::query!(
        "SELECT COUNT(*) FROM agent_tool_call_sources
         WHERE firm_id = {firm.id} AND run_id = {finished.id} AND source_type = 'firm_memory' AND source_id = {mem.id}"
    )
    .scalar()
    .await?
    .unwrap_or(0);
    assert_eq!(source_touches, 1);

    // Deleting the unlinked memory scrubs the run that touched it.
    app.delete(format!("/erp/juridico/memoria/{}", mem.id))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let run_after = AgentRun::find_or_fail(finished.id).await?;
    assert!(run_after.answer_encrypted.is_none());
    let tc_after = AgentToolCall::query()
        .filter(AgentToolCall::firm_id.eq(firm.id) & AgentToolCall::run_id.eq(finished.id))
        .first_or_fail()
        .await?;
    assert!(tc_after.result_encrypted.is_none());

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn subtask_retry_dedupes_proposals_and_caps_proposals_and_tool_calls(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin(&app).await?;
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

#[laravel::test(app = app_with_gemini)]
async fn session_show_redacts_run_when_case_access_is_revoked_or_sealed(app: Application) -> laravel::Result<()> {
    let (firm, _admin, _) = setup_firm_and_admin(&app).await?;
    let lawyer = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("autonomo");

    let use_perm = Permission::query()
        .filter(Permission::key.eq("agentes.usar"))
        .first()
        .await?
        .expect("agentes.usar");
    let lawyer_membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm.id) & FirmUser::user_id.eq(lawyer.id))
        .first()
        .await?
        .expect("lawyer membership");
    create!(ProfilePermission {
        profile_id: lawyer_membership.profile_id,
        permission_id: use_perm.id,
    })
    .await?;

    let mut case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso com acesso revogado".to_string(),
        status: "active".to_string(),
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: lawyer.id,
        legal_case_id: Some(case.id),
        title_encrypted: "Sessão do advogado".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: lawyer.id,
        legal_case_id: Some(case.id),
        status: "completed".to_string(),
        prompt_encrypted: "Analisar processo".to_string(),
        plan_json_encrypted: Some(
            serde_json::json!([{"agent_type":"processo","objective":"Objetivo sensível do caso"}]).to_string(),
        ),
        answer_encrypted: Some("Resposta sensível sobre o processo".to_string()),
        token_budget: 10_000,
        tokens_used: 40,
    })
    .await?;
    let subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Objetivo sensível do caso".to_string(),
        output_encrypted: Some("Saída sensível da subtarefa".to_string()),
        steps_used: 1,
        tokens_used: 20,
    })
    .await?;
    create!(AgentProposal {
        firm_id: firm.id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: subtask.id,
        legal_case_id: Some(case.id),
        agent_type: "processo".to_string(),
        kind: "create_task".to_string(),
        status: "pending".to_string(),
        title_encrypted: "Título secreto da proposta".to_string(),
        payload_encrypted: r#"{"title":"Dados secretos da proposta"}"#.to_string(),
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;

    // Seal the case (or revoke access) -> session show must redact answer, subtask output, plan objective, and proposal payload.
    case.write_text(
        app::models::legal_case::CaseText {
            title: "Caso selado".to_string(),
            case_number: None,
            description: Some("Sigilo".to_string()),
            subject: None,
            opposing_party: None,
        },
        true,
    )
    .await?;

    let body = app
        .get(format!("/erp/juridico/agentes/{}", session.id))
        .acting_as(&lawyer)
        .await
        .assert_status(200)
        .text();

    assert!(body.contains("Conteúdo oculto por restrição de acesso ao processo."));
    assert!(!body.contains("Resposta sensível sobre o processo"));
    assert!(!body.contains("Objetivo sensível do caso"));
    assert!(!body.contains("Saída sensível da subtarefa"));
    assert!(!body.contains("Dados secretos da proposta"));

    // Owner who lost case access also gets redacted audit HTML, JSON, and CSV exports (A8 audit parity).
    let audit_html = app
        .get(format!("/erp/juridico/agentes/{}/auditoria", session.id))
        .acting_as(&lawyer)
        .await
        .assert_status(200)
        .text();
    assert!(!audit_html.contains("Analisar processo"));
    assert!(!audit_html.contains("Resposta sensível sobre o processo"));
    assert!(!audit_html.contains("Objetivo sensível do caso"));
    assert!(!audit_html.contains("Título secreto da proposta"));
    assert!(!audit_html.contains("Dados secretos da proposta"));

    let audit_json_text = app
        .get(format!(
            "/erp/juridico/agentes/{}/runs/{}/auditoria.json",
            session.id, run.id
        ))
        .acting_as(&lawyer)
        .await
        .assert_status(200)
        .text();
    let audit_json: serde_json::Value = serde_json::from_str(&audit_json_text).unwrap();
    assert!(audit_json.get("prompt").is_none());
    assert!(audit_json.get("answer").is_none());
    assert_eq!(audit_json["plan"][0]["objective"], serde_json::Value::Null);
    assert!(!audit_json_text.contains("Objetivo sensível do caso"));

    let audit_csv = app
        .get(format!(
            "/erp/juridico/agentes/{}/runs/{}/auditoria.csv",
            session.id, run.id
        ))
        .acting_as(&lawyer)
        .await
        .assert_status(200)
        .text();
    assert!(!audit_csv.contains("Resposta sensível sobre o processo"));
    assert!(!audit_csv.contains("Objetivo sensível do caso"));
    assert!(!audit_csv.contains("Dados secretos da proposta"));

    Ok(())
}

#[laravel::test]
async fn concurrent_record_proposal_dedupes_and_enforces_cap(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin(&app).await?;
    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None::<i64>,
        title_encrypted: "Concorrência".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None::<i64>,
        status: "running".to_string(),
        prompt_encrypted: "Propor".to_string(),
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

    // Two concurrent identical proposals must both return Ok with the exact same proposal id.
    let same_payload = r#"{"title":"Mesma proposta","content":"Corpo","scope":"firm","legal_case_id":null}"#;
    let (r1, r2) = tokio::join!(
        app::services::agent_runtime::proposals::record_proposal(
            firm.id,
            session.id,
            run.id,
            subtask.id,
            None,
            "processo",
            "propose_memory",
            "Mesma proposta",
            same_payload,
        ),
        app::services::agent_runtime::proposals::record_proposal(
            firm.id,
            session.id,
            run.id,
            subtask.id,
            None,
            "processo",
            "propose_memory",
            "Mesma proposta",
            same_payload,
        )
    );
    let p1 = r1?;
    let p2 = r2?;
    assert_eq!(p1.id, p2.id);

    // 12 concurrent distinct proposals (with 1 already present) must stop at MAX_PROPOSALS_PER_RUN (10).
    let mut handles = Vec::with_capacity(12);
    for i in 0..12 {
        let payload = format!(r#"{{"title":"Prop {i}","content":"Corpo {i}","scope":"firm","legal_case_id":null}}"#);
        let title = format!("Prop {i}");
        let firm_id = firm.id;
        let session_id = session.id;
        let run_id = run.id;
        let subtask_id = subtask.id;
        handles.push(laravel::task::spawn(async move {
            app::services::agent_runtime::proposals::record_proposal(
                firm_id,
                session_id,
                run_id,
                subtask_id,
                None,
                "processo",
                "propose_memory",
                &title,
                &payload,
            )
            .await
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
    assert_eq!(ok_count, 9);
    assert_eq!(err_count, 3);

    let total_rows = AgentProposal::query()
        .filter(AgentProposal::firm_id.eq(firm.id) & AgentProposal::run_id.eq(run.id))
        .count()
        .await?;
    assert_eq!(total_rows, 10);

    Ok(())
}
