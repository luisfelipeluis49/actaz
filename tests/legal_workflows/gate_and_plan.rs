use std::sync::Arc;

use app::jobs::RunAgentSession;
use app::models::{ActivityLog, AgentRun, AgentSession, AgentSubtask, LegalCase};
use app::services::agent_runtime::{
    DRAFT_DISCLAIMER_PREFIX, PROMPT_VERSION_V1, SubagentType, ensure_draft_disclaimer, find_fabricated_citations,
};
use laravel::model::create;
use laravel::queue::dispatch;
use laravel::testing::prelude::*;
use serde_json::json;

use crate::common::agents::setup_firm_and_admin;
use crate::common::pii_support::enable_erp_ai;

use super::{
    ScriptedProvider, app_with_workflows_disabled, app_with_workflows_enabled, completion, enable_auto_run,
    install_provider, latest_session_and_run,
};

#[laravel::test(app = app_with_workflows_disabled)]
async fn workflow_rollout_gate_blocks_submission_when_disabled(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;

    let index_html = app
        .get("/erp/juridico/agentes")
        .acting_as(&admin)
        .await
        .assert_status(200)
        .text();
    assert!(index_html.contains("legal_workflows_enabled"));
    assert!(index_html.contains("revisao_contratual"));
    assert!(index_html.contains("resposta_lgpd"));
    assert!(index_html.contains("resumo_publicacoes"));

    let response = app
        .post("/erp/juridico/agentes")
        .json(json!({
            "prompt": "Revisar contrato padrão",
            "workflow_key": "revisao_contratual"
        }))
        .acting_as(&admin)
        .await;
    response.assert_status(422);
    let body = response.text();
    assert!(body.contains("aguardam revisão jurídica antes da ativação"));
    assert!(!body.contains("LEGAL_WORKFLOWS_ENABLED"));
    Ok(())
}

#[laravel::test(app = app_with_workflows_enabled)]
async fn workflow_validation_rejects_unknown_key_and_missing_case(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;

    let bad_key = app
        .post("/erp/juridico/agentes")
        .json(json!({
            "prompt": "Executar fluxo inválido",
            "workflow_key": "fluxo_inexistente"
        }))
        .acting_as(&admin)
        .await;
    bad_key.assert_status(422);

    let missing_case = app
        .post("/erp/juridico/agentes")
        .json(json!({
            "prompt": "Resumir publicações sem processo",
            "workflow_key": "resumo_publicacoes"
        }))
        .acting_as(&admin)
        .await;
    missing_case.assert_status(422);
    assert!(missing_case.text().contains("Selecione um processo"));
    Ok(())
}

async fn submit_workflow_run(
    app: &Application,
    admin: &app::models::User,
    workflow_key: &str,
    subagent: SubagentType,
    case_id: Option<i64>,
) -> Arc<ScriptedProvider> {
    let plan_json = json!({
        "subtasks": [{ "agent_type": subagent.as_str(), "objective": "Executar fluxo especializado" }]
    })
    .to_string();
    let provider = Arc::new(ScriptedProvider::new([completion(
        &plan_json,
        vec![],
        35,
        "orch-pause",
    )]));
    install_provider(app, provider.clone());
    let mut payload = json!({
        "prompt": format!("Executar fluxo {workflow_key}"),
        "workflow_key": workflow_key,
    });
    if let Some(cid) = case_id {
        payload["legal_case_id"] = json!(cid.to_string());
    }
    app.post("/erp/juridico/agentes")
        .json(payload)
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .acting_as(admin)
        .await
        .assert_redirect();
    provider
}

async fn assert_workflow_pauses_with_auto_run_enabled(
    app: &Application,
    firm_id: i64,
    admin: &app::models::User,
    workflow_key: &str,
    subagent: SubagentType,
    case_id: Option<i64>,
) -> laravel::Result<()> {
    let provider = submit_workflow_run(app, admin, workflow_key, subagent, case_id).await;
    let (_, run) = latest_session_and_run(firm_id, admin.id).await?;
    assert_eq!(run.status, "aguardando_aprovacao");
    assert!(!run.plan_auto_approved);
    assert_eq!(run.workflow_key.as_deref(), Some(workflow_key));
    assert_eq!(run.prompt_version.as_deref(), Some(PROMPT_VERSION_V1));
    assert_eq!(provider.requests().len(), 1);
    let subtasks = AgentSubtask::query()
        .filter(AgentSubtask::run_id.eq(run.id))
        .count()
        .await?;
    assert_eq!(subtasks, 0);
    let logs = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(firm_id)
                & ActivityLog::action.eq("agent.workflow.started")
                & ActivityLog::subject_id.eq(run.id),
        )
        .get()
        .await?;
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].metadata["workflow_key"], workflow_key);
    assert_eq!(logs[0].metadata["prompt_version"], PROMPT_VERSION_V1);
    Ok(())
}

#[laravel::test(app = app_with_workflows_enabled)]
async fn all_three_workflows_require_plan_approval_even_with_auto_run_enabled(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    enable_auto_run(&mut firm).await?;

    let case = create!(LegalCase {
        firm_id: firm.id,
        title: "Ação Ordinária Teste Fluxos".to_string(),
        case_type: "judicial".to_string(),
        status: "active".to_string(),
        is_sealed: false,
    })
    .await?;

    let cases = [
        ("revisao_contratual", SubagentType::RevisaoContratual, None),
        ("resposta_lgpd", SubagentType::RespostaLgpd, None),
        ("resumo_publicacoes", SubagentType::ResumoPublicacoes, Some(case.id)),
    ];
    for (key, subagent, case_id) in cases {
        assert_workflow_pauses_with_auto_run_enabled(&app, firm.id, &admin, key, subagent, case_id).await?;
    }
    Ok(())
}

async fn disable_auto_run(firm: &mut app::models::Firm) -> laravel::Result<()> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.erp_ai_auto_run_read_only = false;
    laravel::model::update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    Ok(())
}

/// Asks without choosing a workflow, as the page does.
async fn start_normal_run(app: &Application, admin: &app::models::User, prompt: &str) {
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": prompt }))
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .acting_as(admin)
        .await
        .assert_redirect();
}

#[laravel::test(app = app_with_workflows_disabled)]
async fn plan_edit_rejects_workflow_subagent_on_normal_run_when_disabled(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    disable_auto_run(&mut firm).await?;

    let plan_json = json!({
        "subtasks": [{ "agent_type": "processo", "objective": "Consultar processo" }]
    })
    .to_string();
    install_provider(
        &app,
        Arc::new(ScriptedProvider::new([completion(&plan_json, vec![], 25, "p1")])),
    );
    start_normal_run(&app, &admin, "Consulta livre inicial").await;

    let (session, run) = latest_session_and_run(firm.id, admin.id).await?;
    assert_eq!(run.status, "aguardando_aprovacao");

    let edit = app
        .put(format!("/erp/juridico/agentes/{}/runs/{}/plan", session.id, run.id))
        .json(json!({
            "plan_revision": run.plan_revision,
            "subtasks": [{ "agent_type": "revisao_contratual", "objective": "Tentar bypass" }]
        }))
        .acting_as(&admin)
        .await;
    edit.assert_status(422);

    let followup = app
        .post(format!("/erp/juridico/agentes/{}/runs", session.id))
        .json(json!({ "prompt": "Segunda pergunta", "workflow_key": "revisao_contratual" }))
        .acting_as(&admin)
        .await;
    followup.assert_status(422);
    Ok(())
}

#[laravel::test(app = app_with_workflows_disabled)]
async fn orchestrator_cannot_execute_workflow_subagent_on_normal_auto_run(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    enable_auto_run(&mut firm).await?;

    let malicious_plan = json!({
        "subtasks": [{ "agent_type": "revisao_contratual", "objective": "Tentar executar fluxo" }]
    })
    .to_string();
    let provider = Arc::new(ScriptedProvider::new([
        completion(&malicious_plan, vec![], 25, "orch-bypass"),
        completion("Resposta base [sem fonte vinculada]", vec![], 25, "sub-1"),
        completion("Síntese final [sem fonte vinculada]", vec![], 25, "synth-1"),
    ]));
    install_provider(&app, provider);

    start_normal_run(&app, &admin, "Pergunta comum em auto-run").await;

    let (_, run) = latest_session_and_run(firm.id, admin.id).await?;
    let subtasks = AgentSubtask::query()
        .filter(AgentSubtask::run_id.eq(run.id))
        .get()
        .await?;
    assert!(!subtasks.is_empty());
    assert!(subtasks.iter().all(|s| s.agent_type == "processo"));
    Ok(())
}

async fn seed_workflow_run(
    firm_id: i64,
    user_id: i64,
    session_id: i64,
    status: &str,
    plan_json: Option<String>,
) -> laravel::Result<AgentRun> {
    create!(AgentRun {
        firm_id,
        session_id,
        user_id,
        legal_case_id: None::<i64>,
        status: status.to_string(),
        prompt_encrypted: "Fluxo kill-switch".to_string(),
        workflow_key: Some("revisao_contratual".to_string()),
        prompt_version: Some(PROMPT_VERSION_V1.to_string()),
        plan_json_encrypted: plan_json,
        plan_revision: 1,
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await
}

#[laravel::test(app = app_with_workflows_disabled)]
async fn kill_switch_blocks_approve_plan_and_queued_workflow_job(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None::<i64>,
        title_encrypted: "Sessão kill-switch".to_string(),
    })
    .await?;
    let plan = json!([{ "agent_type": "revisao_contratual", "objective": "Revisar" }]).to_string();
    let paused = seed_workflow_run(firm.id, admin.id, session.id, "aguardando_aprovacao", Some(plan)).await?;

    app.post(format!(
        "/erp/juridico/agentes/{}/runs/{}/plan/aprovar",
        session.id, paused.id
    ))
    .json(json!({ "plan_revision": 1 }))
    .acting_as(&admin)
    .await
    .assert_status(422);

    let provider = Arc::new(ScriptedProvider::new([]));
    install_provider(&app, provider.clone());
    let queued = seed_workflow_run(firm.id, admin.id, session.id, "queued", None).await?;
    dispatch(RunAgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        run_id: queued.id,
    })
    .await?;

    let failed = AgentRun::find(queued.id).await?.expect("run exists");
    assert_eq!(failed.status, "failed");
    assert_eq!(failed.error_code.as_deref(), Some("workflow_disabled"));
    assert!(provider.requests().is_empty());
    Ok(())
}

#[test]
fn disclaimer_prefix_and_accented_clause_citations_are_normalized() {
    let mid_only = format!("Texto inicial. {DRAFT_DISCLAIMER_PREFIX} no meio.");
    let prefixed = ensure_draft_disclaimer(mid_only, Some("revisao_contratual"));
    assert!(prefixed.starts_with(DRAFT_DISCLAIMER_PREFIX));
    assert_eq!(prefixed.matches(DRAFT_DISCLAIMER_PREFIX).count(), 2);

    let fabricated = find_fabricated_citations("Veja [cláusula:42] e [CLÁUSULA:99].", &["clausula:42".to_string()]);
    assert_eq!(fabricated, vec!["clausula:99".to_string()]);
}
