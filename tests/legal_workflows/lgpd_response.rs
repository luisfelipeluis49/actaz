use std::sync::Arc;

use app::models::{AgentRun, AgentSession, AgentSubtask, DataSubjectRequest, Firm, User};
use app::services::agent_runtime::tools::execute_tool;
use app::services::agent_runtime::{DRAFT_DISCLAIMER_PREFIX, StoredCitations, SubagentType};
use app::services::agents::{FakeLlmProvider, ToolCall};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::json;

use crate::common::agents::setup_firm_and_admin;
use crate::common::pii_support::enable_erp_ai;

use super::{
    ScriptedProvider, app_with_workflows_enabled, approve_plan, completion, install_provider, latest_session_and_run,
    serialized_requests,
};

async fn seed_dsar(firm_id: i64, request_type: &str, status: &str) -> laravel::Result<DataSubjectRequest> {
    create!(DataSubjectRequest {
        firm_id,
        contact_id: None::<i64>,
        request_type: request_type.to_string(),
        channel: "manual".to_string(),
        received_on: civil::date(2026, 12, 1),
        due_on: civil::date(2026, 12, 16),
        status: status.to_string(),
        revision: 1,
    })
    .await
}

fn lgpd_provider(own_dsar_id: i64) -> Arc<ScriptedProvider> {
    let plan_json = json!({
        "subtasks": [{ "agent_type": "resposta_lgpd", "objective": "Minutar resposta ao titular" }]
    })
    .to_string();
    let tool_call = ToolCall {
        id: "call-lgpd-1".to_string(),
        name: "listar_solicitacoes_lgpd".to_string(),
        arguments: json!({ "limit": 10 }),
    };
    Arc::new(ScriptedProvider::new([
        completion(&plan_json, vec![], 30, "lgpd-orch"),
        completion("", vec![tool_call], 25, "lgpd-sub-1"),
        completion(
            &format!("Minuta referente a [lgpd:{own_dsar_id}] e ref falsa [lgpd:999999]."),
            vec![],
            30,
            "lgpd-sub-2",
        ),
        completion(
            &format!("Resposta ao titular [lgpd:{own_dsar_id}] com citação inexistente [lgpd:999999]."),
            vec![],
            35,
            "lgpd-synth",
        ),
    ]))
}

async fn seed_collaborator_subtask(firm_id: i64, collaborator_id: i64) -> laravel::Result<(AgentRun, AgentSubtask)> {
    let session = create!(AgentSession {
        firm_id,
        user_id: collaborator_id,
        legal_case_id: None::<i64>,
        title_encrypted: "Teste permissão LGPD".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id,
        session_id: session.id,
        user_id: collaborator_id,
        legal_case_id: None::<i64>,
        status: "running".to_string(),
        prompt_encrypted: "Consultar LGPD".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let sub = create!(AgentSubtask {
        firm_id,
        run_id: run.id,
        agent_type: SubagentType::RespostaLgpd.as_str().to_string(),
        status: "running".to_string(),
        objective_encrypted: "Listar DSAR".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;
    Ok((run, sub))
}

async fn assert_collaborator_denied_lgpd_tool(firm_id: i64, request_id: i64) -> laravel::Result<()> {
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let (run, sub) = seed_collaborator_subtask(firm_id, collaborator.id).await?;
    let call = ToolCall {
        id: "denied-lgpd".to_string(),
        name: "listar_solicitacoes_lgpd".to_string(),
        arguments: json!({ "request_id": request_id }),
    };
    let out = execute_tool(
        &collaborator,
        firm_id,
        run.id,
        sub.id,
        SubagentType::RespostaLgpd,
        None,
        &FakeLlmProvider,
        "fake-embed",
        &call,
    )
    .await?;
    assert_eq!(out.outcome, "denied");
    assert!(out.citations.is_empty());
    Ok(())
}

fn assert_lgpd_run_outputs(finished: &AgentRun, own_dsar_id: i64, foreign_dsar_id: i64, sent: &str) {
    assert_eq!(finished.status, "completed");
    assert!(
        finished
            .answer_encrypted
            .as_deref()
            .unwrap()
            .starts_with(DRAFT_DISCLAIMER_PREFIX)
    );
    assert!(!sent.contains(&format!("lgpd:{foreign_dsar_id}")));
    let citations: StoredCitations = finished
        .citations_json_encrypted
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();
    assert!(
        citations
            .citations
            .iter()
            .any(|c| c.ref_key == format!("lgpd:{own_dsar_id}"))
    );
    assert_eq!(citations.fabricated_citations, vec!["lgpd:999999".to_string()]);
}

#[laravel::test(app = app_with_workflows_enabled)]
async fn resposta_lgpd_enforces_permission_firm_isolation_and_citations(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let own_dsar = seed_dsar(firm.id, "acesso", "em_analise").await?;
    let other_firm = create!(Firm::factory() {
        name: "Escritório Concorrente LGPD",
        slug: "outro-escritorio-lgpd-wf",
    })
    .await?;
    let foreign_dsar = seed_dsar(other_firm.id, "eliminacao", "recebida").await?;
    assert_collaborator_denied_lgpd_tool(firm.id, own_dsar.id).await?;

    let provider = lgpd_provider(own_dsar.id);
    install_provider(&app, provider.clone());
    app.post("/erp/juridico/agentes")
        .json(json!({
            "prompt": "Minutar resposta para solicitação LGPD em análise",
            "workflow_key": "resposta_lgpd"
        }))
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(&app).await)
        .acting_as(&admin)
        .await
        .assert_redirect();

    let (session, paused) = latest_session_and_run(firm.id, admin.id).await?;
    let finished = approve_plan(&app, &admin, session.id, paused.id, paused.plan_revision).await?;
    assert_lgpd_run_outputs(&finished, own_dsar.id, foreign_dsar.id, &serialized_requests(&provider));
    assert_malformed_request_id_and_legal_basis(&admin, firm.id, own_dsar.id).await?;
    Ok(())
}

async fn call_lgpd_tool(
    user: &User,
    firm_id: i64,
    run_id: i64,
    sub_id: i64,
    args: serde_json::Value,
) -> laravel::Result<app::services::agent_runtime::tools::ToolExecutionOutput> {
    let call = ToolCall {
        id: "lgpd-check".to_string(),
        name: "listar_solicitacoes_lgpd".to_string(),
        arguments: args,
    };
    execute_tool(
        user,
        firm_id,
        run_id,
        sub_id,
        SubagentType::RespostaLgpd,
        None,
        &FakeLlmProvider,
        "fake-embed",
        &call,
    )
    .await
}

async fn assert_malformed_request_id_and_legal_basis(admin: &User, firm_id: i64, dsar_id: i64) -> laravel::Result<()> {
    let (run, sub) = seed_collaborator_subtask(firm_id, admin.id).await?;
    let bad_out = call_lgpd_tool(admin, firm_id, run.id, sub.id, json!({ "request_id": "abc" })).await?;
    assert_eq!(bad_out.outcome, "error");

    let ok_out = call_lgpd_tool(admin, firm_id, run.id, sub.id, json!({ "request_id": dsar_id })).await?;
    assert_eq!(ok_out.outcome, "ok");
    let basis = ok_out.result["items"][0]["legal_basis_note"].as_str().unwrap_or("");
    assert!(basis.contains("Art. 18, I e II"));
    Ok(())
}
