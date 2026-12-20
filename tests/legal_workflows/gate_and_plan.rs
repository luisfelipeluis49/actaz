use std::sync::Arc;

use app::models::{ActivityLog, AgentSubtask, LegalCase};
use app::services::agent_runtime::{PROMPT_VERSION_V1, SubagentType};
use laravel::model::create;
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
    assert!(response.text().contains("LEGAL_WORKFLOWS_ENABLED=false"));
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
