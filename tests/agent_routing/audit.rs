use super::{
    app_with_gemini, enable_erp_ai_for_firm, ok_completion, orchestrator_plan, post_agent_session, set_identity,
    setup_firm_and_admin, swap_scripted,
};
use app::models::{AgentMessageRecord, AgentRun, AgentSession, AiUsageEvent};
use app::services::agent_routing::FirmMonthlyUsage;
use app::services::agents::{LlmError, ModelTier};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

#[laravel::test(app = app_with_gemini)]
async fn optional_classifier_runs_when_enabled_and_influences_tier(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _admin_profile) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin, true).await?;
    set_identity(&mut firm, |identity| identity.ai_classifier_enabled = true).await?;

    let scripted = swap_scripted(
        &app,
        [
            ok_completion(r#"{"complexity":"complexo"}"#, "fake-fast-v1", 10, "req-cls"),
            ok_completion(
                r#"{"subtasks":[{"agent_type":"processo","objective":"Analisar"}]}"#,
                "fake-reasoning-v1",
                20,
                "req-orch",
            ),
            ok_completion("Resultado [sem fonte vinculada]", "fake-balanced-v1", 20, "req-sub"),
            ok_completion("Síntese [sem fonte vinculada]", "fake-reasoning-v1", 20, "req-synth"),
        ],
    );

    let body = json!({ "prompt": "Faça uma análise complexa de risco recursal." });
    assert_eq!(post_agent_session(&app, &admin, body).await.status(), 302);

    let reqs = scripted.requests();
    assert_eq!(reqs.len(), 4);
    assert_eq!(reqs[0].tier, ModelTier::Fast); // classifier
    assert_eq!(reqs[1].tier, ModelTier::Reasoning); // orchestrator
    assert_eq!(reqs[2].tier, ModelTier::Balanced); // subagent
    assert_eq!(reqs[3].tier, ModelTier::Reasoning); // synthesiser
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn failed_orchestrator_and_classifier_calls_are_audited(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _admin_profile) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin, true).await?;
    set_identity(&mut firm, |identity| identity.ai_classifier_enabled = true).await?;
    swap_scripted(&app, [Err(LlmError::Timeout), Err(LlmError::Transport)]);

    let body = json!({ "prompt": "Auditar falhas de provedor." });
    assert_eq!(post_agent_session(&app, &admin, body).await.status(), 302);

    let cls_err = AgentMessageRecord::query()
        .filter(
            AgentMessageRecord::firm_id.eq(firm.id)
                & AgentMessageRecord::role.eq("classifier")
                & AgentMessageRecord::finish_reason.eq("timeout"),
        )
        .first()
        .await?;
    assert!(cls_err.is_some());

    let orch_err = AgentMessageRecord::query()
        .filter(
            AgentMessageRecord::firm_id.eq(firm.id)
                & AgentMessageRecord::role.eq("orchestrator")
                & AgentMessageRecord::finish_reason.eq("unavailable"),
        )
        .first()
        .await?;
    assert!(orch_err.is_some());
    Ok(())
}

async fn seed_boundary_run(firm_id: i64, admin_id: i64) -> laravel::Result<(AgentSession, AgentRun)> {
    let sess = create!(AgentSession {
        firm_id: firm_id,
        user_id: admin_id,
        legal_case_id: None,
        title_encrypted: "Boundary".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: sess.id,
        user_id: admin_id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Boundary".to_string(),
        token_budget: 1000,
        tokens_used: 120,
    })
    .await?;
    Ok((sess, run))
}

/// One orchestrator message at 23:30 on 2026-11-30 (Sao Paulo) and one usage event at 00:30 on 2026-12-01.
async fn seed_month_boundary_usage(firm_id: i64, admin_id: i64) -> laravel::Result<()> {
    let (sess, run) = seed_boundary_run(firm_id, admin_id).await?;

    // 2026-12-01T02:30:00Z == 2026-11-30 23:30:00 America/Sao_Paulo (November!)
    let nov_br_ts: Timestamp = "2026-12-01T02:30:00Z".parse().unwrap();
    create!(AgentMessageRecord {
        firm_id: firm_id,
        session_id: sess.id,
        run_id: run.id,
        subtask_id: None,
        role: "orchestrator".to_string(),
        content_encrypted: "ok".to_string(),
        total_tokens: Some(120),
        created_at: nov_br_ts,
    })
    .await?;

    // 2026-12-01T03:30:00Z == 2026-12-01 00:30:00 America/Sao_Paulo (December!)
    let dec_br_ts: Timestamp = "2026-12-01T03:30:00Z".parse().unwrap();
    let ev = create!(AiUsageEvent {
        firm_id: firm_id,
        purpose: "transcricao".to_string(),
        tier: "fast".to_string(),
        model: Some("fake-fast-v1".to_string()),
        total_tokens: 45,
        created_at: dec_br_ts,
    })
    .await?;

    assert_usage_events_append_only(ev.id).await;
    Ok(())
}

async fn assert_usage_events_append_only(ev_id: i64) {
    // Append-only trigger blocks plain DELETE on ai_usage_events.
    assert!(
        db::query!("DELETE FROM ai_usage_events WHERE id = {ev_id}")
            .statement()
            .await
            .is_err()
    );
}

async fn assert_usage_by_sao_paulo_month(firm_id: i64) -> laravel::Result<()> {
    let at_nov_end: Timestamp = "2026-12-01T02:59:59Z".parse().unwrap();
    let usage_nov = FirmMonthlyUsage::load_at(firm_id, at_nov_end).await?;
    assert_eq!(usage_nov.tokens_used, 165); // 120 (Nov) + 45 (event)

    let at_dec_start: Timestamp = "2026-12-01T03:00:00Z".parse().unwrap();
    let usage_dec = FirmMonthlyUsage::load_at(firm_id, at_dec_start).await?;
    assert_eq!(usage_dec.tokens_used, 45); // Nov-BR message excluded!
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn sao_paulo_month_boundary_and_ai_usage_events_and_mid_run_accumulation(
    app: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _admin_profile) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin, true).await?;
    seed_month_boundary_usage(firm.id, admin.id).await?;
    assert_usage_by_sao_paulo_month(firm.id).await?;

    // Mid-run accumulation: set budget to 50; orchestrator spends 60 tokens, so synthesiser degrades to Fast.
    set_identity(&mut firm, |identity| identity.ai_monthly_token_budget = Some(50)).await?;
    let scripted = swap_scripted(
        &app,
        [
            orchestrator_plan("fake-balanced-v1", "Consultar", 60, "req-mid-orch"),
            ok_completion("Sub [sem fonte vinculada]", "fake-fast-v1", 10, "req-mid-sub"),
            ok_completion("Synth [sem fonte vinculada]", "fake-fast-v1", 10, "req-mid-synth"),
        ],
    );

    let body = json!({ "prompt": "Teste de acúmulo intra-execução." });
    assert_eq!(post_agent_session(&app, &admin, body).await.status(), 302);

    let reqs = scripted.requests();
    assert_eq!(reqs.len(), 3);
    assert_eq!(reqs[0].tier, ModelTier::Balanced); // orchestrator before spend
    assert_eq!(reqs[1].tier, ModelTier::Fast); // subagent degraded
    assert_eq!(reqs[2].tier, ModelTier::Fast); // synthesiser degraded!

    let synth_msg = AgentMessageRecord::query()
        .filter(
            AgentMessageRecord::firm_id.eq(firm.id)
                & AgentMessageRecord::role.eq("synthesiser")
                & AgentMessageRecord::routing_degraded.eq(true),
        )
        .first()
        .await?;
    assert!(synth_msg.is_some());
    Ok(())
}
