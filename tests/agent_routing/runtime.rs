use super::{ScriptedProvider, app_with_gemini, enable_erp_ai_for_firm, ok_completion, setup_firm_and_admin};
use app::models::{AgentMessageRecord, AgentRun, AgentSession, Firm, FirmUser, User};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{LlmError, ModelTier};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

#[laravel::test(app = app_with_gemini)]
async fn runtime_records_routing_audit_fields_and_respects_user_mode_and_cap(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _admin_profile) = setup_firm_and_admin().await?;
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
    let (mut firm, admin, _admin_profile) = setup_firm_and_admin().await?;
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

    let failed_attempt_msg = AgentMessageRecord::query()
        .filter(
            AgentMessageRecord::firm_id.eq(firm.id)
                & AgentMessageRecord::role.eq("subagent")
                & AgentMessageRecord::finish_reason.eq("error"),
        )
        .first()
        .await?
        .expect("failed first attempt audited");
    assert_eq!(failed_attempt_msg.tier.as_deref(), Some("fast"));
    assert!(!failed_attempt_msg.routing_escalated);
    assert_eq!(failed_attempt_msg.content_encrypted.as_str(), "");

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
    let (mut firm_a, admin_a, admin_profile) = setup_firm_and_admin().await?;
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
