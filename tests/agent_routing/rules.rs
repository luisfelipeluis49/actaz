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
    let (firm_a, admin, _admin_profile) = setup_firm_and_admin().await?;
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

    // Budget exceeding MAX_MONTHLY_TOKEN_BUDGET returns 422.
    let res = Box::pin(
        app.post(format!("/adm/site-identity/{}/ai-limits", firm_a.id))
            .acting_as(&admin)
            .json(json!({
                "max_tier": "balanced",
                "monthly_token_budget": 1_000_000_000_001_i64,
                "transfer_settings_revision": 0,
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
