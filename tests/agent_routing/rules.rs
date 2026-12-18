use super::setup_firm_and_admin;
use app::models::{ActivityLog, Firm, FirmUser, Profile, User};
use app::services::agent_routing::{
    self, FirmMonthlyUsage, FirmRoutingSettings, PromptComplexity, RoutingBlocked, RoutingFeatures, RoutingPurpose,
    UserRoutingMode,
};
use app::services::agent_runtime::SubagentType;
use app::services::agents::ModelTier;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// The default rule picks `tier` for the purpose when nothing else is configured.
fn assert_default_rule(purpose: RoutingPurpose, tier: ModelTier, reason_code: &str) {
    let d = agent_routing::select(
        &purpose,
        &RoutingFeatures::default(),
        &FirmRoutingSettings::default(),
        &FirmMonthlyUsage::default(),
    )
    .unwrap();
    assert_eq!(d.tier, tier);
    assert_eq!(d.reason_code, reason_code);
}

/// Multimodal subagent goes to Balanced, and never routes to a non-multimodal tier.
fn assert_multimodal_safety() {
    let settings = FirmRoutingSettings::default();
    let usage = FirmMonthlyUsage::default();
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
fn default_routing_rules_per_purpose_and_multimodal_safety() {
    assert_default_rule(RoutingPurpose::Classificador, ModelTier::Fast, "default_classifier");
    assert_default_rule(
        RoutingPurpose::ValidacaoDocumento,
        ModelTier::Fast,
        "default_document_check",
    );
    assert_default_rule(RoutingPurpose::Transcricao, ModelTier::Fast, "default_transcription");
    assert_default_rule(
        RoutingPurpose::Orquestrador,
        ModelTier::Balanced,
        "default_orchestrator",
    );
    assert_default_rule(RoutingPurpose::Sintetizador, ModelTier::Balanced, "default_synthesiser");
    assert_default_rule(
        RoutingPurpose::Subagente(SubagentType::Prazos),
        ModelTier::Fast,
        "default_subagent_lookup",
    );
    assert_multimodal_safety();
}

/// Routes a `processo` subagent with the given features and firm settings.
fn select_processo(features: RoutingFeatures, settings: &FirmRoutingSettings) -> agent_routing::RoutingDecision {
    let usage = FirmMonthlyUsage { tokens_used: 0 };
    let purpose = RoutingPurpose::Subagente(SubagentType::Processo);
    agent_routing::select(&purpose, &features, settings, &usage).unwrap()
}

fn assert_explicit_mode_and_cap_rules() {
    // Explicit mode overrides default rule.
    let deep = || RoutingFeatures {
        user_mode: Some(UserRoutingMode::RaciocinioProfundo),
        ..Default::default()
    };
    let d = select_processo(deep(), &FirmRoutingSettings::default());
    assert_eq!(d.tier, ModelTier::Reasoning);
    assert_eq!(d.requested_tier, ModelTier::Reasoning);
    assert!(!d.capped);

    // Firm cap overrides explicit mode.
    let capped = FirmRoutingSettings {
        max_tier: ModelTier::Balanced,
        ..Default::default()
    };
    let d = select_processo(deep(), &capped);
    assert_eq!(d.tier, ModelTier::Balanced);
    assert_eq!(d.requested_tier, ModelTier::Reasoning);
    assert!(d.capped);
    assert_eq!(d.reason_code, "capped_by_firm_max_tier");

    // Escalation steps up once and respects firm cap.
    let retried = RoutingFeatures {
        retry_count: 1,
        ..Default::default()
    };
    let d = select_processo(retried, &FirmRoutingSettings::default());
    assert_eq!(d.tier, ModelTier::Balanced);
    assert!(d.escalated);
    assert_eq!(d.reason_code, "escalated_after_failure");
}

/// Budget exhausted: degrades to Fast for read-only, refuses for non-read-only.
fn assert_budget_exhaustion_rules() {
    let exhausted_settings = FirmRoutingSettings {
        max_tier: ModelTier::Reasoning,
        monthly_token_budget: Some(1_000),
        classifier_enabled: false,
    };
    let exhausted_usage = FirmMonthlyUsage { tokens_used: 1_000 };
    let orchestrate = |is_read_only: bool| {
        let features = RoutingFeatures {
            is_read_only,
            ..Default::default()
        };
        agent_routing::select(
            &RoutingPurpose::Orquestrador,
            &features,
            &exhausted_settings,
            &exhausted_usage,
        )
    };

    let d = orchestrate(true).unwrap();
    assert_eq!(d.tier, ModelTier::Fast);
    assert!(d.degraded);
    assert_eq!(d.reason_code, "degraded_budget_exhausted");

    assert_eq!(orchestrate(false), Err(RoutingBlocked::MonthlyBudgetExhausted));
}

#[test]
fn explicit_mode_cap_budget_and_escalation_rules() {
    assert_explicit_mode_and_cap_rules();
    assert_budget_exhaustion_rules();

    // Classifier complex hint bumps orchestrator to Reasoning (within cap).
    let d = agent_routing::select(
        &RoutingPurpose::Orquestrador,
        &RoutingFeatures {
            classified_complexity: Some(PromptComplexity::Complexo),
            ..Default::default()
        },
        &FirmRoutingSettings::default(),
        &FirmMonthlyUsage { tokens_used: 0 },
    )
    .unwrap();
    assert_eq!(d.tier, ModelTier::Reasoning);
    assert_eq!(d.reason_code, "classifier_complex_orchestrator");
}

async fn post_ai_limits(
    app: &Application,
    (firm_id, actor): (i64, &User),
    body: serde_json::Value,
) -> laravel::testing::TestResponse {
    Box::pin(
        app.post(format!("/adm/site-identity/{firm_id}/ai-limits"))
            .acting_as(actor)
            .json(body)
            .into_future(),
    )
    .await
}

fn ai_limits_body(monthly_token_budget: i64, transfer_settings_revision: i64) -> serde_json::Value {
    json!({
        "max_tier": "balanced",
        "monthly_token_budget": monthly_token_budget,
        "transfer_settings_revision": transfer_settings_revision,
    })
}

async fn assert_limits_saved(firm_id: i64, admin: &User) -> laravel::Result<()> {
    let reloaded = Firm::find(firm_id).await?.unwrap();
    let identity = reloaded.public_site_identity.unwrap();
    assert_eq!(identity.effective_ai_max_tier(), ModelTier::Balanced);
    assert_eq!(identity.ai_monthly_token_budget, Some(5000));
    assert!(identity.ai_classifier_enabled);
    assert_eq!(identity.ai_limits_confirmed_by, Some(admin.id));
    assert!(identity.ai_limits_confirmed_on.is_some());
    assert_eq!(identity.transfer_settings_revision, 1);

    let log = ActivityLog::query()
        .filter(ActivityLog::firm_id.eq(firm_id) & ActivityLog::action.eq("firm.ai_limits_updated"))
        .first()
        .await?;
    assert!(log.is_some());
    Ok(())
}

async fn create_collaborator(firm_id: i64) -> laravel::Result<User> {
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
        firm_id: firm_id,
        user_id: member.id,
        profile_id: collab_profile.id,
    })
    .await?;
    Ok(member)
}

#[laravel::test]
async fn admin_ai_limits_permissions_cross_firm_and_stale_revision(app: Application) -> laravel::Result<()> {
    let (firm_a, admin, _admin_profile) = setup_firm_and_admin().await?;
    let firm_b = create!(Firm::factory() {}).await?;
    let member = create_collaborator(firm_a.id).await?;

    // Non-admin gets 403.
    let res = post_ai_limits(&app, (firm_a.id, &member), ai_limits_body(5000, 0)).await;
    assert_eq!(res.status(), 403);

    // Admin hitting another firm gets 404.
    let res = post_ai_limits(&app, (firm_b.id, &admin), ai_limits_body(5000, 0)).await;
    assert_eq!(res.status(), 404);

    // Stale revision fails with 422.
    let res = post_ai_limits(&app, (firm_a.id, &admin), ai_limits_body(5000, 999)).await;
    assert_eq!(res.status(), 422);

    // Budget exceeding MAX_MONTHLY_TOKEN_BUDGET returns 422.
    let res = post_ai_limits(&app, (firm_a.id, &admin), ai_limits_body(1_000_000_000_001, 0)).await;
    assert_eq!(res.status(), 422);

    // Valid revision saves limits, bumps revision, and records activity_log.
    let mut valid = ai_limits_body(5000, 0);
    valid["classifier_enabled"] = json!(true);
    let res = post_ai_limits(&app, (firm_a.id, &admin), valid).await;
    assert_eq!(res.status(), 302);
    assert_limits_saved(firm_a.id, &admin).await?;

    // Touched page sets encrypt_history and cache-control: private, no-store.
    let page = Box::pin(app.get("/adm/site-identity").acting_as(&admin).into_future()).await;
    assert_eq!(page.status(), 200);
    assert_eq!(page.header("cache-control"), Some("private, no-store"));
    Ok(())
}
