use super::{
    ScriptedProvider, app_with_gemini, enable_erp_ai_for_firm, ok_completion, orchestrator_plan, post_agent_session,
    set_identity, setup_firm_and_admin, swap_scripted,
};
use crate::common::encrypted::text;
use app::models::{AgentMessageRecord, AgentRun, AgentSession, Firm, FirmUser, User};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{AgentCompletion, LlmError, ModelTier};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

async fn latest_run(firm_id: i64) -> laravel::Result<AgentRun> {
    let session = AgentSession::query()
        .filter(AgentSession::firm_id.eq(firm_id))
        .order_by(AgentSession::id.desc())
        .first()
        .await?
        .unwrap();
    Ok(AgentRun::query()
        .filter(AgentRun::session_id.eq(session.id))
        .first()
        .await?
        .unwrap())
}

/// Every LLM message of the run is capped to Balanced although the user asked for deep reasoning.
async fn assert_messages_capped_by_firm(run_id: i64) -> laravel::Result<()> {
    let llm_msgs = AgentMessageRecord::query()
        .filter(AgentMessageRecord::run_id.eq(run_id) & AgentMessageRecord::role.ne("user"))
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
    Ok(())
}

/// JSON & CSV audit exports include routing fields and the no-store header.
async fn assert_exports_include_routing(app: &Application, admin: &User, run: &AgentRun) {
    let base = format!("/erp/juridico/agentes/{}/runs/{}", run.session_id, run.id);
    let json_res = Box::pin(app.get(format!("{base}/auditoria.json")).acting_as(admin).into_future()).await;
    assert_eq!(json_res.status(), 200);
    assert_eq!(json_res.header("cache-control"), Some("private, no-store"));
    let exported: serde_json::Value = serde_json::from_str(&json_res.text()).unwrap();
    assert_eq!(exported["llm_calls"][0]["requested_tier"], "reasoning");
    assert_eq!(exported["llm_calls"][0]["routing_capped"], true);
    assert_eq!(
        exported["llm_calls"][0]["routing_reason_code"],
        "capped_by_firm_max_tier"
    );

    let csv_res = Box::pin(app.get(format!("{base}/auditoria.csv")).acting_as(admin).into_future()).await;
    assert_eq!(csv_res.status(), 200);
    assert_eq!(csv_res.header("cache-control"), Some("private, no-store"));
    let csv_body = csv_res.text();
    assert!(csv_body.contains("requested_tier"));
    assert!(csv_body.contains("capped_by_firm_max_tier"));
}

fn balanced_run_responses() -> [Result<AgentCompletion, LlmError>; 3] {
    [
        orchestrator_plan("fake-balanced-v1", "Consultar dados", 30, "req-orch"),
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
    ]
}

#[laravel::test(app = app_with_gemini)]
async fn runtime_records_routing_audit_fields_and_respects_user_mode_and_cap(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _admin_profile) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin, true).await?;
    // Cap firm at Balanced.
    set_identity(&mut firm, |identity| identity.ai_max_tier = Some(ModelTier::Balanced)).await?;

    let scripted = swap_scripted(&app, balanced_run_responses());

    // User requests raciocinio_profundo, but firm cap is balanced.
    let body = json!({
        "prompt": "Analise profundamente a estratégia deste processo.",
        "routing_mode": "raciocinio_profundo",
    });
    assert_eq!(post_agent_session(&app, &admin, body).await.status(), 302);

    let requests = scripted.requests();
    assert_eq!(requests.len(), 3);
    assert!(requests.iter().all(|r| r.tier == ModelTier::Balanced));

    let run = latest_run(firm.id).await?;
    assert_eq!(run.routing_mode, "raciocinio_profundo");
    assert_messages_capped_by_firm(run.id).await?;
    assert_exports_include_routing(&app, &admin, &run).await;
    Ok(())
}

/// The subagent starts on Fast, fails with InvalidResponse, escalates once to Balanced, and succeeds.
async fn assert_escalation_after_failure(app: &Application, firm_id: i64, admin: &User) -> laravel::Result<()> {
    let scripted = swap_scripted(
        app,
        [
            orchestrator_plan("fake-balanced-v1", "Buscar dados", 20, "req-orch"),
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
        ],
    );
    let body = json!({ "prompt": "Verifique o processo." });
    assert_eq!(post_agent_session(app, admin, body).await.status(), 302);

    let reqs = scripted.requests();
    assert_eq!(reqs.len(), 4);
    assert_eq!(reqs[0].tier, ModelTier::Balanced); // orchestrator
    assert_eq!(reqs[1].tier, ModelTier::Fast); // subagent attempt 1
    assert_eq!(reqs[2].tier, ModelTier::Balanced); // subagent escalated attempt 2
    assert_eq!(reqs[3].tier, ModelTier::Balanced); // synthesiser

    assert_escalation_audited(firm_id).await
}

async fn assert_escalation_audited(firm_id: i64) -> laravel::Result<()> {
    let failed_attempt_msg = AgentMessageRecord::query()
        .filter(
            AgentMessageRecord::firm_id.eq(firm_id)
                & AgentMessageRecord::role.eq("subagent")
                & AgentMessageRecord::finish_reason.eq("invalid_response"),
        )
        .first()
        .await?
        .expect("failed first attempt audited");
    assert_eq!(failed_attempt_msg.tier.as_deref(), Some("fast"));
    assert!(!failed_attempt_msg.routing_escalated);
    assert_eq!(text(&failed_attempt_msg.content_encrypted), "");

    let esc_msg = AgentMessageRecord::query()
        .filter(
            AgentMessageRecord::firm_id.eq(firm_id)
                & AgentMessageRecord::role.eq("subagent")
                & AgentMessageRecord::routing_escalated.eq(true),
        )
        .first()
        .await?
        .expect("escalated message recorded");
    assert_eq!(esc_msg.tier.as_deref(), Some("balanced"));
    assert_eq!(esc_msg.routing_reason_code.as_deref(), Some("escalated_after_failure"));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn subtask_escalates_once_on_failure_and_never_above_firm_cap(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _admin_profile) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin, true).await?;
    assert_escalation_after_failure(&app, firm.id, &admin).await?;

    // Now cap firm at Fast: subagent failure at Fast must NOT escalate or retry at Fast.
    set_identity(&mut firm, |identity| identity.ai_max_tier = Some(ModelTier::Fast)).await?;
    let capped_scripted = swap_scripted(
        &app,
        [
            orchestrator_plan("fake-fast-v1", "Buscar dados", 20, "req-orch-2"),
            Err(LlmError::InvalidResponse),
        ],
    );
    let body = json!({ "prompt": "Outra consulta." });
    assert_eq!(post_agent_session(&app, &admin, body).await.status(), 302);
    // Only orchestrator + 1 subagent attempt (no retry at same tier).
    assert_eq!(capped_scripted.requests().len(), 2);
    Ok(())
}

/// Firm B with its own admin and a 100 token budget.
async fn create_firm_b(admin_profile_id: i64) -> laravel::Result<(Firm, User)> {
    let mut firm_b = create!(Firm::factory() {}).await?;
    let admin_b = create!(User::factory() {
        email: "admin.b.routing@example.com".to_string(),
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile_id,
    })
    .await?;
    enable_erp_ai_for_firm(&mut firm_b, &admin_b, false).await?;
    set_identity(&mut firm_b, |identity| identity.ai_monthly_token_budget = Some(100)).await?;
    Ok((firm_b, admin_b))
}

/// Seeds 150 tokens of usage in the firm.
async fn seed_exhausted_usage(firm_id: i64, admin_id: i64) -> laravel::Result<()> {
    let sess_a = create!(AgentSession {
        firm_id: firm_id,
        user_id: admin_id,
        legal_case_id: None,
        title_encrypted: "Sessão A".to_string(),
    })
    .await?;
    let run_a = create!(AgentRun {
        firm_id: firm_id,
        session_id: sess_a.id,
        user_id: admin_id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Pergunta".to_string(),
        token_budget: 1000,
        tokens_used: 150,
    })
    .await?;
    create!(AgentMessageRecord {
        firm_id: firm_id,
        session_id: sess_a.id,
        run_id: run_a.id,
        subtask_id: None,
        role: "orchestrator".to_string(),
        content_encrypted: "ok".to_string(),
        total_tokens: Some(150),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn budget_exhaustion_degrades_read_only_and_refuses_non_read_only_with_cross_firm_isolation(
    app: Application,
) -> laravel::Result<()> {
    let (mut firm_a, admin_a, admin_profile) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm_a, &admin_a, false).await?;

    // Set firm A monthly budget to 100 tokens.
    set_identity(&mut firm_a, |identity| identity.ai_monthly_token_budget = Some(100)).await?;
    let (_firm_b, admin_b) = create_firm_b(admin_profile.id).await?;
    seed_exhausted_usage(firm_a.id, admin_a.id).await?;

    // Firm A (non-read-only) is refused with 422 pt-BR message.
    let body = json!({ "prompt": "Nova análise após orçamento esgotado." });
    assert_eq!(post_agent_session(&app, &admin_a, body).await.status(), 422);

    // Firm B is unaffected by Firm A's usage!
    app.swap(RuntimeLlmOverride(Some(Arc::new(ScriptedProvider::default()))));
    let body = json!({ "prompt": "Análise no escritório B." });
    assert_eq!(post_agent_session(&app, &admin_b, body).await.status(), 302);

    assert_read_only_run_degrades_to_fast(&app, &mut firm_a, &admin_a).await?;
    Ok(())
}

/// Switch the firm to read-only auto-run: it degrades to Fast instead of refusing.
async fn assert_read_only_run_degrades_to_fast(
    app: &Application,
    firm_a: &mut Firm,
    admin_a: &User,
) -> laravel::Result<()> {
    set_identity(firm_a, |identity| identity.erp_ai_auto_run_read_only = true).await?;
    let degraded_scripted = swap_scripted(
        app,
        [
            orchestrator_plan("fake-fast-v1", "Consultar", 10, "req-deg-orch"),
            ok_completion("Resumo [sem fonte vinculada]", "fake-fast-v1", 10, "req-deg-sub"),
            ok_completion("Final [sem fonte vinculada]", "fake-fast-v1", 10, "req-deg-synth"),
        ],
    );
    let body = json!({ "prompt": "Consulta somente leitura." });
    assert_eq!(post_agent_session(app, admin_a, body).await.status(), 302);
    assert!(degraded_scripted.requests().iter().all(|r| r.tier == ModelTier::Fast));

    let deg_msg = AgentMessageRecord::query()
        .filter(AgentMessageRecord::firm_id.eq(firm_a.id) & AgentMessageRecord::routing_degraded.eq(true))
        .first()
        .await?;
    assert!(deg_msg.is_some());
    Ok(())
}
