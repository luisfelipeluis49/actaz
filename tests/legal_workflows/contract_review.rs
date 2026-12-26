use crate::common::encrypted::{plain, text};
use std::sync::Arc;

use app::models::{AgentRun, AgentToolCall, User};
use app::services::agent_runtime::{DRAFT_DISCLAIMER_PREFIX, PROMPT_VERSION_V1, StoredCitations};
use app::services::agents::ToolCall;
use app::services::document_templates::versioning::{ClauseInput, create_clause};
use laravel::testing::prelude::*;
use serde_json::json;

use crate::common::agents::setup_firm_and_admin;
use crate::common::pii_support::enable_erp_ai;

use super::{
    ScriptedProvider, app_with_workflows_enabled, approve_plan, completion, install_provider, latest_session_and_run,
    serialized_requests,
};

async fn seed_playbook_clause(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    create_clause(
        firm_id,
        user_id,
        ClauseInput {
            category: "foro",
            title: "Foro de Eleição Padrão",
            tags: "foro,contrato",
            applies_to: Some("prestacao_servicos"),
            body: "Fica eleito o foro da Comarca de São Paulo/SP para dirimir controvérsias.",
            change_note: Some("Versão inicial"),
        },
    )
    .await
}

fn parse_stored_citations(run: &AgentRun) -> StoredCitations {
    plain(&run.citations_json_encrypted)
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default()
}

fn contract_review_provider(clause_id: i64) -> Arc<ScriptedProvider> {
    let plan_json = json!({
        "subtasks": [{ "agent_type": "revisao_contratual", "objective": "Comparar cláusula de foro" }]
    })
    .to_string();
    let tool_call = ToolCall {
        id: "call-playbook-1".to_string(),
        name: "listar_clausulas_playbook".to_string(),
        arguments: json!({ "category": "foro", "limit": 5 }),
    };
    Arc::new(ScriptedProvider::new([
        completion(&plan_json, vec![], 30, "rc-orch"),
        completion("", vec![tool_call], 25, "rc-sub-1"),
        completion(
            &format!("Foro compatível com [clausula:{clause_id}] e desvio em [clausula:999999]."),
            vec![],
            30,
            "rc-sub-2",
        ),
        completion(
            &format!("Análise baseada em [clausula:{clause_id}] e referência inexistente [clausula:999999]."),
            vec![],
            35,
            "rc-synth",
        ),
    ]))
}

async fn assert_audit_export_json(app: &Application, admin: &User, session_id: i64, run_id: i64, workflow_key: &str) {
    let export_json = app
        .get(format!(
            "/erp/juridico/agentes/{session_id}/runs/{run_id}/auditoria.json"
        ))
        .acting_as(admin)
        .await
        .assert_status(200)
        .text();
    let parsed: serde_json::Value = serde_json::from_str(&export_json).expect("valid audit json");
    assert_eq!(parsed["workflow_key"], workflow_key);
    assert_eq!(parsed["prompt_version"], PROMPT_VERSION_V1);
    assert!(
        parsed["draft_disclaimer"]
            .as_str()
            .unwrap()
            .contains(DRAFT_DISCLAIMER_PREFIX)
    );
}

async fn assert_session_and_audit_pages(
    app: &Application,
    admin: &User,
    session_id: i64,
    run_id: i64,
    workflow_key: &str,
) {
    let session_html = app
        .get(format!("/erp/juridico/agentes/{session_id}"))
        .acting_as(admin)
        .await
        .assert_status(200)
        .text();
    assert!(session_html.contains(workflow_key));
    assert!(session_html.contains(PROMPT_VERSION_V1));
    assert!(session_html.contains("draft_disclaimer"));

    let audit_html = app
        .get(format!("/erp/juridico/agentes/{session_id}/auditoria"))
        .acting_as(admin)
        .await
        .assert_status(200)
        .text();
    assert!(audit_html.contains(workflow_key));
    assert!(audit_html.contains(PROMPT_VERSION_V1));
    assert_audit_export_json(app, admin, session_id, run_id, workflow_key).await;
}

async fn assert_contract_run_outputs(finished: &AgentRun, clause_id: i64) -> laravel::Result<()> {
    assert_eq!(finished.status, "completed");
    assert_eq!(finished.workflow_key.as_deref(), Some("revisao_contratual"));
    assert_eq!(finished.prompt_version.as_deref(), Some(PROMPT_VERSION_V1));
    let answer = text(&finished.answer_encrypted);
    assert!(answer.starts_with(DRAFT_DISCLAIMER_PREFIX));
    let citations = parse_stored_citations(finished);
    assert!(
        citations
            .citations
            .iter()
            .any(|c| c.ref_key == format!("clausula:{clause_id}"))
    );
    assert_eq!(citations.fabricated_citations, vec!["clausula:999999".to_string()]);
    let tool_calls = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(finished.id))
        .get()
        .await?;
    assert!(tool_calls.iter().any(|tc| tc.tool_name == "listar_clausulas_playbook"));
    Ok(())
}

#[laravel::test(app = app_with_workflows_enabled)]
async fn revisao_contratual_executes_redacts_cpf_and_flags_fabricated_clause(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let clause_id = seed_playbook_clause(firm.id, admin.id).await?;
    let provider = contract_review_provider(clause_id);
    install_provider(&app, provider.clone());

    let raw_cpf = crate::common::pii_fixture::CPF[0].value;
    app.post("/erp/juridico/agentes")
        .json(json!({
            "prompt": format!("Revise o contrato do cliente CPF {raw_cpf} frente ao playbook."),
            "workflow_key": "revisao_contratual"
        }))
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(&app).await)
        .acting_as(&admin)
        .await
        .assert_redirect();

    let (session, paused) = latest_session_and_run(firm.id, admin.id).await?;
    let finished = approve_plan(&app, &admin, session.id, paused.id, paused.plan_revision).await?;
    assert!(!serialized_requests(&provider).contains(raw_cpf));
    assert_contract_run_outputs(&finished, clause_id).await?;
    assert_session_and_audit_pages(&app, &admin, session.id, finished.id, "revisao_contratual").await;
    Ok(())
}
