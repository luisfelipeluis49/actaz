use std::collections::VecDeque;
use std::future::IntoFuture;
use std::sync::{Arc, Mutex};

use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::{ActivityLog, AgentMessageRecord, AgentRun, AgentSession, Firm, FirmUser, Profile, User};
use app::services::agent_routing::{
    self, FirmMonthlyUsage, FirmRoutingSettings, PromptComplexity, RoutingBlocked, RoutingFeatures, RoutingPurpose,
    UserRoutingMode,
};
use app::services::agent_runtime::{RuntimeLlmOverride, SubagentType};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, ModelTier,
    TokenUsage,
};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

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
                let model = match request.tier {
                    ModelTier::Fast => "fake-fast-v1",
                    ModelTier::Balanced => "fake-balanced-v1",
                    ModelTier::Reasoning => "fake-reasoning-v1",
                };
                Ok(AgentCompletion {
                    content: "Resposta padrão [sem fonte vinculada]".to_string(),
                    provider: "fake".to_string(),
                    model: model.to_string(),
                    tool_calls: Vec::new(),
                    citations: Vec::new(),
                    finish_reason: Some("completed".to_string()),
                    usage: Some(TokenUsage {
                        input_tokens: Some(15),
                        output_tokens: Some(25),
                        thought_tokens: None,
                        total_tokens: Some(40),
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

fn ok_completion(content: &str, model: &str, total_tokens: u64, req_id: &str) -> Result<AgentCompletion, LlmError> {
    Ok(AgentCompletion {
        content: content.to_string(),
        provider: "fake".to_string(),
        model: model.to_string(),
        tool_calls: Vec::new(),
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

async fn enable_erp_ai_for_firm(firm: &mut Firm, admin: &User, auto_run_read_only: bool) -> laravel::Result<()> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some(DEFAULT_WEBSITE_TRANSFER_DESTINATION.to_string());
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some("2026-12-06".to_string());
    identity.erp_ai_confirmed_by = Some(admin.id);
    identity.erp_ai_auto_run_read_only = auto_run_read_only;
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    Ok(())
}

/// Structural guard: `src/services/agent_routing/` must remain data-agnostic and never touch
/// case records, sealed text, or court credentials.
#[test]
fn agent_routing_cannot_reach_case_or_credential_data() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/services/agent_routing");
    let mut file_count = 0usize;
    for entry in std::fs::read_dir(dir).expect("agent_routing dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        file_count += 1;
        let source = std::fs::read_to_string(&path).expect("read routing source");
        for forbidden in [
            "LegalCase",
            "legal_cases",
            "CourtCredential",
            "court_credentials",
            "sealed_text",
            "secrecy_lift_decision",
        ] {
            assert!(
                !source.contains(forbidden),
                "forbidden identifier {forbidden} in {}",
                path.display()
            );
        }
    }
    assert!(file_count >= 1);
}

#[test]
fn default_routing_rules_per_purpose_and_multimodal_safety() {
    let settings = FirmRoutingSettings::default();
    let usage = FirmMonthlyUsage::default();
    let base = RoutingFeatures::default();

    let d = agent_routing::select(&RoutingPurpose::Classificador, &base, &settings, &usage).unwrap();
    assert_eq!(d.tier, ModelTier::Fast);
    assert_eq!(d.reason_code, "default_classifier");

    let d = agent_routing::select(&RoutingPurpose::ValidacaoDocumento, &base, &settings, &usage).unwrap();
    assert_eq!(d.tier, ModelTier::Fast);
    assert_eq!(d.reason_code, "default_document_check");

    let d = agent_routing::select(&RoutingPurpose::Transcricao, &base, &settings, &usage).unwrap();
    assert_eq!(d.tier, ModelTier::Fast);
    assert_eq!(d.reason_code, "default_transcription");

    let d = agent_routing::select(&RoutingPurpose::Orquestrador, &base, &settings, &usage).unwrap();
    assert_eq!(d.tier, ModelTier::Balanced);
    assert_eq!(d.reason_code, "default_orchestrator");

    let d = agent_routing::select(&RoutingPurpose::Sintetizador, &base, &settings, &usage).unwrap();
    assert_eq!(d.tier, ModelTier::Balanced);
    assert_eq!(d.reason_code, "default_synthesiser");

    let d = agent_routing::select(
        &RoutingPurpose::Subagente(SubagentType::Prazos),
        &base,
        &settings,
        &usage,
    )
    .unwrap();
    assert_eq!(d.tier, ModelTier::Fast);
    assert_eq!(d.reason_code, "default_subagent_lookup");

    // Multimodal subagent goes to Balanced, and never routes to a non-multimodal tier.
    let multimodal_fast_unsupported = RoutingFeatures {
        has_attachments: true,
        user_mode: Some(UserRoutingMode::Rapido),
        supports_multimodal_per_tier: [false, true, true],
        ..Default::default()
    };
    let d = agent_routing::select(
        &RoutingPurpose::Subagente(SubagentType::Documentos),
        &multimodal_fast_unsupported,
        &settings,
        &usage,
    )
    .unwrap();
    assert_eq!(d.tier, ModelTier::Balanced);
    assert_eq!(d.reason_code, "multimodal_requires_capable_tier");

    // If firm cap is Fast and Fast doesn't support multimodal, block rather than route to non-multimodal tier.
    let capped_fast = FirmRoutingSettings {
        max_tier: ModelTier::Fast,
        ..Default::default()
    };
    let blocked = agent_routing::select(
        &RoutingPurpose::Transcricao,
        &multimodal_fast_unsupported,
        &capped_fast,
        &usage,
    );
    assert_eq!(blocked, Err(RoutingBlocked::MultimodalUnsupportedWithinCap));
}

#[test]
fn explicit_mode_cap_budget_and_escalation_rules() {
    let usage = FirmMonthlyUsage { tokens_used: 0 };

    // Explicit mode overrides default rule.
    let d = agent_routing::select(
        &RoutingPurpose::Subagente(SubagentType::Processo),
        &RoutingFeatures {
            user_mode: Some(UserRoutingMode::RaciocinioProfundo),
            ..Default::default()
        },
        &FirmRoutingSettings::default(),
        &usage,
    )
    .unwrap();
    assert_eq!(d.tier, ModelTier::Reasoning);
    assert_eq!(d.requested_tier, ModelTier::Reasoning);
    assert!(!d.capped);

    // Firm cap overrides explicit mode.
    let d = agent_routing::select(
        &RoutingPurpose::Subagente(SubagentType::Processo),
        &RoutingFeatures {
            user_mode: Some(UserRoutingMode::RaciocinioProfundo),
            ..Default::default()
        },
        &FirmRoutingSettings {
            max_tier: ModelTier::Balanced,
            ..Default::default()
        },
        &usage,
    )
    .unwrap();
    assert_eq!(d.tier, ModelTier::Balanced);
    assert_eq!(d.requested_tier, ModelTier::Reasoning);
    assert!(d.capped);
    assert_eq!(d.reason_code, "capped_by_firm_max_tier");

    // Escalation steps up once and respects firm cap.
    let d = agent_routing::select(
        &RoutingPurpose::Subagente(SubagentType::Processo),
        &RoutingFeatures {
            retry_count: 1,
            ..Default::default()
        },
        &FirmRoutingSettings::default(),
        &usage,
    )
    .unwrap();
    assert_eq!(d.tier, ModelTier::Balanced);
    assert!(d.escalated);
    assert_eq!(d.reason_code, "escalated_after_failure");

    // Budget exhausted: degrades to Fast for read-only, refuses for non-read-only.
    let exhausted_settings = FirmRoutingSettings {
        max_tier: ModelTier::Reasoning,
        monthly_token_budget: Some(1_000),
        classifier_enabled: false,
    };
    let exhausted_usage = FirmMonthlyUsage { tokens_used: 1_000 };

    let d = agent_routing::select(
        &RoutingPurpose::Orquestrador,
        &RoutingFeatures {
            is_read_only: true,
            ..Default::default()
        },
        &exhausted_settings,
        &exhausted_usage,
    )
    .unwrap();
    assert_eq!(d.tier, ModelTier::Fast);
    assert!(d.degraded);
    assert_eq!(d.reason_code, "degraded_budget_exhausted");

    let blocked = agent_routing::select(
        &RoutingPurpose::Orquestrador,
        &RoutingFeatures {
            is_read_only: false,
            ..Default::default()
        },
        &exhausted_settings,
        &exhausted_usage,
    );
    assert_eq!(blocked, Err(RoutingBlocked::MonthlyBudgetExhausted));

    // Classifier complex hint bumps orchestrator to Reasoning (within cap).
    let d = agent_routing::select(
        &RoutingPurpose::Orquestrador,
        &RoutingFeatures {
            classified_complexity: Some(PromptComplexity::Complexo),
            ..Default::default()
        },
        &FirmRoutingSettings::default(),
        &usage,
    )
    .unwrap();
    assert_eq!(d.tier, ModelTier::Reasoning);
    assert_eq!(d.reason_code, "classifier_complex_orchestrator");
}

#[laravel::test]
async fn admin_ai_limits_permissions_cross_firm_and_stale_revision(app: Application) -> laravel::Result<()> {
    let (firm_a, admin, _admin_profile) = setup_firm_and_admin(&app).await?;
    let firm_b = create!(Firm::factory() {}).await?;

    let collab_profile = Profile::query()
        .filter(Profile::name.eq("Collaborator"))
        .first()
        .await?
        .expect("collab profile");
    let member = create!(User::factory() {
        email: "collab.limits@gammarogoncalves.com.br".to_string(),
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: member.id,
        profile_id: collab_profile.id,
    })
    .await?;

    // Non-admin gets 403.
    let res = Box::pin(
        app.post(format!("/adm/site-identity/{}/ai-limits", firm_a.id))
            .acting_as(&member)
            .json(json!({
                "max_tier": "balanced",
                "monthly_token_budget": 5000,
                "transfer_settings_revision": 0,
            }))
            .into_future(),
    )
    .await;
    assert_eq!(res.status(), 403);

    // Admin hitting another firm gets 404.
    let res = Box::pin(
        app.post(format!("/adm/site-identity/{}/ai-limits", firm_b.id))
            .acting_as(&admin)
            .json(json!({
                "max_tier": "balanced",
                "monthly_token_budget": 5000,
                "transfer_settings_revision": 0,
            }))
            .into_future(),
    )
    .await;
    assert_eq!(res.status(), 404);

    // Stale revision fails with 422.
    let res = Box::pin(
        app.post(format!("/adm/site-identity/{}/ai-limits", firm_a.id))
            .acting_as(&admin)
            .json(json!({
                "max_tier": "balanced",
                "monthly_token_budget": 5000,
                "transfer_settings_revision": 999,
            }))
            .into_future(),
    )
    .await;
    assert_eq!(res.status(), 422);

    // Valid revision saves limits, bumps revision, and records activity_log.
    let res = Box::pin(
        app.post(format!("/adm/site-identity/{}/ai-limits", firm_a.id))
            .acting_as(&admin)
            .json(json!({
                "max_tier": "balanced",
                "monthly_token_budget": 5000,
                "classifier_enabled": true,
                "transfer_settings_revision": 0,
            }))
            .into_future(),
    )
    .await;
    assert_eq!(res.status(), 302);

    let reloaded = Firm::find(firm_a.id).await?.unwrap();
    let identity = reloaded.public_site_identity.unwrap();
    assert_eq!(identity.effective_ai_max_tier(), ModelTier::Balanced);
    assert_eq!(identity.ai_monthly_token_budget, Some(5000));
    assert!(identity.ai_classifier_enabled);
    assert_eq!(identity.ai_limits_confirmed_by, Some(admin.id));
    assert!(identity.ai_limits_confirmed_on.is_some());
    assert_eq!(identity.transfer_settings_revision, 1);

    let log = ActivityLog::query()
        .filter(ActivityLog::firm_id.eq(firm_a.id) & ActivityLog::action.eq("firm.ai_limits_updated"))
        .first()
        .await?;
    assert!(log.is_some());

    // Touched page sets encrypt_history and cache-control: private, no-store.
    let page = Box::pin(app.get("/adm/site-identity").acting_as(&admin).into_future()).await;
    assert_eq!(page.status(), 200);
    assert_eq!(page.header("cache-control"), Some("private, no-store"));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn runtime_records_routing_audit_fields_and_respects_user_mode_and_cap(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _admin_profile) = setup_firm_and_admin(&app).await?;
    enable_erp_ai_for_firm(&mut firm, &admin, true).await?;

    // Cap firm at Balanced.
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.ai_max_tier = Some(ModelTier::Balanced);
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;

    let scripted = Arc::new(ScriptedProvider::new([
        ok_completion(
            r#"{"subtasks":[{"agent_type":"processo","objective":"Consultar dados"}]}"#,
            "fake-balanced-v1",
            30,
            "req-orch",
        ),
        ok_completion(
            "Resumo encontrado [sem fonte vinculada]",
            "fake-balanced-v1",
            20,
            "req-sub",
        ),
        ok_completion(
            "Resposta final [sem fonte vinculada]",
            "fake-balanced-v1",
            25,
            "req-synth",
        ),
    ]));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    // User requests raciocinio_profundo, but firm cap is balanced.
    let res = Box::pin(
        app.post("/erp/juridico/agentes")
            .acting_as(&admin)
            .json(json!({
                "prompt": "Analise profundamente a estratégia deste processo.",
                "routing_mode": "raciocinio_profundo",
            }))
            .into_future(),
    )
    .await;
    assert_eq!(res.status(), 302);

    let requests = scripted.requests();
    assert_eq!(requests.len(), 3);
    assert!(requests.iter().all(|r| r.tier == ModelTier::Balanced));

    let session = AgentSession::query()
        .filter(AgentSession::firm_id.eq(firm.id))
        .order_by(AgentSession::id.desc())
        .first()
        .await?
        .unwrap();
    let run = AgentRun::query()
        .filter(AgentRun::session_id.eq(session.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(run.routing_mode, "raciocinio_profundo");

    let llm_msgs = AgentMessageRecord::query()
        .filter(AgentMessageRecord::run_id.eq(run.id) & AgentMessageRecord::role.ne("user"))
        .order_by(AgentMessageRecord::id.asc())
        .get()
        .await?;
    assert_eq!(llm_msgs.len(), 3);
    for msg in &llm_msgs {
        assert_eq!(msg.tier.as_deref(), Some("balanced"));
        assert_eq!(msg.requested_tier.as_deref(), Some("reasoning"));
        assert!(msg.routing_capped);
        assert_eq!(msg.routing_reason_code.as_deref(), Some("capped_by_firm_max_tier"));
    }

    // Verify JSON & CSV audit exports include routing fields and no-store header.
    let json_res = Box::pin(
        app.get(format!(
            "/erp/juridico/agentes/{}/runs/{}/auditoria.json",
            session.id, run.id
        ))
        .acting_as(&admin)
        .into_future(),
    )
    .await;
    assert_eq!(json_res.status(), 200);
    assert_eq!(json_res.header("cache-control"), Some("private, no-store"));
    let exported: serde_json::Value = serde_json::from_str(&json_res.text()).unwrap();
    assert_eq!(exported["llm_calls"][0]["requested_tier"], "reasoning");
    assert_eq!(exported["llm_calls"][0]["routing_capped"], true);
    assert_eq!(
        exported["llm_calls"][0]["routing_reason_code"],
        "capped_by_firm_max_tier"
    );

    let csv_res = Box::pin(
        app.get(format!(
            "/erp/juridico/agentes/{}/runs/{}/auditoria.csv",
            session.id, run.id
        ))
        .acting_as(&admin)
        .into_future(),
    )
    .await;
    assert_eq!(csv_res.status(), 200);
    assert_eq!(csv_res.header("cache-control"), Some("private, no-store"));
    let csv_body = csv_res.text();
    assert!(csv_body.contains("requested_tier"));
    assert!(csv_body.contains("capped_by_firm_max_tier"));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn subtask_escalates_once_on_failure_and_never_above_firm_cap(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _admin_profile) = setup_firm_and_admin(&app).await?;
    enable_erp_ai_for_firm(&mut firm, &admin, true).await?;

    // Subagent starts on Fast, fails with InvalidResponse, escalates once to Balanced, and succeeds.
    let scripted = Arc::new(ScriptedProvider::new([
        ok_completion(
            r#"{"subtasks":[{"agent_type":"processo","objective":"Buscar dados"}]}"#,
            "fake-balanced-v1",
            20,
            "req-orch",
        ),
        Err(LlmError::InvalidResponse),
        ok_completion(
            "Recuperado em Balanced [sem fonte vinculada]",
            "fake-balanced-v1",
            30,
            "req-sub-esc",
        ),
        ok_completion(
            "Resposta final [sem fonte vinculada]",
            "fake-balanced-v1",
            25,
            "req-synth",
        ),
    ]));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    let res = Box::pin(
        app.post("/erp/juridico/agentes")
            .acting_as(&admin)
            .json(json!({
                "prompt": "Verifique o processo.",
            }))
            .into_future(),
    )
    .await;
    assert_eq!(res.status(), 302);

    let reqs = scripted.requests();
    assert_eq!(reqs.len(), 4);
    assert_eq!(reqs[0].tier, ModelTier::Balanced); // orchestrator
    assert_eq!(reqs[1].tier, ModelTier::Fast); // subagent attempt 1
    assert_eq!(reqs[2].tier, ModelTier::Balanced); // subagent escalated attempt 2
    assert_eq!(reqs[3].tier, ModelTier::Balanced); // synthesiser

    let esc_msg = AgentMessageRecord::query()
        .filter(
            AgentMessageRecord::firm_id.eq(firm.id)
                & AgentMessageRecord::role.eq("subagent")
                & AgentMessageRecord::routing_escalated.eq(true),
        )
        .first()
        .await?
        .expect("escalated message recorded");
    assert_eq!(esc_msg.tier.as_deref(), Some("balanced"));
    assert_eq!(esc_msg.routing_reason_code.as_deref(), Some("escalated_after_failure"));

    // Now cap firm at Fast: subagent failure at Fast must NOT escalate or retry at Fast.
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.ai_max_tier = Some(ModelTier::Fast);
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;

    let capped_scripted = Arc::new(ScriptedProvider::new([
        ok_completion(
            r#"{"subtasks":[{"agent_type":"processo","objective":"Buscar dados"}]}"#,
            "fake-fast-v1",
            20,
            "req-orch-2",
        ),
        Err(LlmError::InvalidResponse),
    ]));
    app.swap(RuntimeLlmOverride(Some(capped_scripted.clone())));
    let res = Box::pin(
        app.post("/erp/juridico/agentes")
            .acting_as(&admin)
            .json(json!({
                "prompt": "Outra consulta.",
            }))
            .into_future(),
    )
    .await;
    assert_eq!(res.status(), 302);
    // Only orchestrator + 1 subagent attempt (no retry at same tier).
    assert_eq!(capped_scripted.requests().len(), 2);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn budget_exhaustion_degrades_read_only_and_refuses_non_read_only_with_cross_firm_isolation(
    app: Application,
) -> laravel::Result<()> {
    let (mut firm_a, admin_a, admin_profile) = setup_firm_and_admin(&app).await?;
    enable_erp_ai_for_firm(&mut firm_a, &admin_a, false).await?;

    // Set firm A monthly budget to 100 tokens.
    let mut id_a = firm_a.public_site_identity.clone().unwrap_or_default();
    id_a.ai_monthly_token_budget = Some(100);
    update!(firm_a {
        public_site_identity: Some(id_a)
    })
    .await?;

    // Create firm B with its own admin and budget 100.
    let mut firm_b = create!(Firm::factory() {}).await?;
    let admin_b = create!(User::factory() {
        email: "admin.b.routing@example.com".to_string(),
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
    })
    .await?;
    enable_erp_ai_for_firm(&mut firm_b, &admin_b, false).await?;
    let mut id_b = firm_b.public_site_identity.clone().unwrap_or_default();
    id_b.ai_monthly_token_budget = Some(100);
    update!(firm_b {
        public_site_identity: Some(id_b)
    })
    .await?;

    // Seed 150 tokens of usage in firm A only.
    let sess_a = create!(AgentSession {
        firm_id: firm_a.id,
        user_id: admin_a.id,
        legal_case_id: None,
        title_encrypted: "Sessão A".to_string(),
    })
    .await?;
    let run_a = create!(AgentRun {
        firm_id: firm_a.id,
        session_id: sess_a.id,
        user_id: admin_a.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Pergunta".to_string(),
        token_budget: 1000,
        tokens_used: 150,
    })
    .await?;
    create!(AgentMessageRecord {
        firm_id: firm_a.id,
        session_id: sess_a.id,
        run_id: run_a.id,
        subtask_id: None,
        role: "orchestrator".to_string(),
        content_encrypted: "ok".to_string(),
        total_tokens: Some(150),
        created_at: laravel::now().timestamp(),
    })
    .await?;

    // Firm A (non-read-only) is refused with 422 pt-BR message.
    let res = Box::pin(
        app.post("/erp/juridico/agentes")
            .acting_as(&admin_a)
            .json(json!({
                "prompt": "Nova análise após orçamento esgotado.",
            }))
            .into_future(),
    )
    .await;
    assert_eq!(res.status(), 422);

    // Firm B is unaffected by Firm A's usage!
    app.swap(RuntimeLlmOverride(Some(Arc::new(ScriptedProvider::default()))));
    let res = Box::pin(
        app.post("/erp/juridico/agentes")
            .acting_as(&admin_b)
            .json(json!({
                "prompt": "Análise no escritório B.",
            }))
            .into_future(),
    )
    .await;
    assert_eq!(res.status(), 302);

    // Switch Firm A to read-only auto-run: now it degrades to Fast instead of refusing.
    let mut id_a = firm_a.public_site_identity.clone().unwrap_or_default();
    id_a.erp_ai_auto_run_read_only = true;
    update!(firm_a {
        public_site_identity: Some(id_a)
    })
    .await?;

    let degraded_scripted = Arc::new(ScriptedProvider::new([
        ok_completion(
            r#"{"subtasks":[{"agent_type":"processo","objective":"Consultar"}]}"#,
            "fake-fast-v1",
            10,
            "req-deg-orch",
        ),
        ok_completion("Resumo [sem fonte vinculada]", "fake-fast-v1", 10, "req-deg-sub"),
        ok_completion("Final [sem fonte vinculada]", "fake-fast-v1", 10, "req-deg-synth"),
    ]));
    app.swap(RuntimeLlmOverride(Some(degraded_scripted.clone())));
    let res = Box::pin(
        app.post("/erp/juridico/agentes")
            .acting_as(&admin_a)
            .json(json!({
                "prompt": "Consulta somente leitura.",
            }))
            .into_future(),
    )
    .await;
    assert_eq!(res.status(), 302);
    assert!(degraded_scripted.requests().iter().all(|r| r.tier == ModelTier::Fast));

    let deg_msg = AgentMessageRecord::query()
        .filter(AgentMessageRecord::firm_id.eq(firm_a.id) & AgentMessageRecord::routing_degraded.eq(true))
        .first()
        .await?;
    assert!(deg_msg.is_some());
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn optional_classifier_runs_when_enabled_and_influences_tier(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _admin_profile) = setup_firm_and_admin(&app).await?;
    enable_erp_ai_for_firm(&mut firm, &admin, true).await?;
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.ai_classifier_enabled = true;
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;

    let scripted = Arc::new(ScriptedProvider::new([
        ok_completion(r#"{"complexity":"complexo"}"#, "fake-fast-v1", 10, "req-cls"),
        ok_completion(
            r#"{"subtasks":[{"agent_type":"processo","objective":"Analisar"}]}"#,
            "fake-reasoning-v1",
            20,
            "req-orch",
        ),
        ok_completion("Resultado [sem fonte vinculada]", "fake-balanced-v1", 20, "req-sub"),
        ok_completion("Síntese [sem fonte vinculada]", "fake-reasoning-v1", 20, "req-synth"),
    ]));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    let res = Box::pin(
        app.post("/erp/juridico/agentes")
            .acting_as(&admin)
            .json(json!({
                "prompt": "Faça uma análise complexa de risco recursal.",
            }))
            .into_future(),
    )
    .await;
    assert_eq!(res.status(), 302);

    let reqs = scripted.requests();
    assert_eq!(reqs.len(), 4);
    assert_eq!(reqs[0].tier, ModelTier::Fast); // classifier
    assert_eq!(reqs[1].tier, ModelTier::Reasoning); // orchestrator
    assert_eq!(reqs[2].tier, ModelTier::Balanced); // subagent
    assert_eq!(reqs[3].tier, ModelTier::Reasoning); // synthesiser
    Ok(())
}
