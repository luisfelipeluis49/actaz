use std::sync::Arc;

use app::models::{Deadline, LegalCase, Publication, User};
use app::services::agent_runtime::{DRAFT_DISCLAIMER_PREFIX, StoredCitations};
use app::services::agents::ToolCall;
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

async fn seed_publication(firm_id: i64, case_id: i64, source_id: &str, raw_text: &str) -> laravel::Result<Publication> {
    create!(Publication {
        firm_id,
        source: "djen".to_string(),
        source_id: source_id.to_string(),
        tribunal: "TJSP".to_string(),
        availability_date: civil::date(2026, 12, 10),
        raw_text: raw_text.to_string(),
        raw_payload: json!({}),
        content_sha256: format!("sha-{source_id}"),
        status: "matched".to_string(),
        legal_case_id: Some(case_id),
        first_seen_at: laravel::now().timestamp(),
        last_seen_at: laravel::now().timestamp(),
    })
    .await
}

fn summary_provider(case_id: i64, sub_text: &str, synth_text: &str) -> Arc<ScriptedProvider> {
    let plan_json = json!({
        "subtasks": [{ "agent_type": "resumo_publicacoes", "objective": "Resumir publicações DJEN" }]
    })
    .to_string();
    let tool_call = ToolCall {
        id: format!("call-pub-{case_id}"),
        name: "list_case_publications".to_string(),
        arguments: json!({ "legal_case_id": case_id }),
    };
    Arc::new(ScriptedProvider::new([
        completion(&plan_json, vec![], 30, "pub-orch"),
        completion("", vec![tool_call], 25, "pub-sub-1"),
        completion(sub_text, vec![], 25, "pub-sub-2"),
        completion(synth_text, vec![], 30, "pub-synth"),
    ]))
}

async fn submit_and_approve_summary(
    app: &Application,
    firm_id: i64,
    admin: &User,
    case_id: i64,
    prompt: &str,
) -> laravel::Result<app::models::AgentRun> {
    app.post("/erp/juridico/agentes")
        .json(json!({
            "prompt": prompt,
            "workflow_key": "resumo_publicacoes",
            "legal_case_id": case_id.to_string()
        }))
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .acting_as(admin)
        .await
        .assert_redirect();
    let (session, paused) = latest_session_and_run(firm_id, admin.id).await?;
    approve_plan(app, admin, session.id, paused.id, paused.plan_revision).await
}

async fn run_open_case_summary(
    app: &Application,
    firm_id: i64,
    admin: &User,
    case_id: i64,
    pub_id: i64,
) -> laravel::Result<()> {
    let provider = summary_provider(
        case_id,
        &format!("Resumo informativo de [publicacao:{pub_id}]."),
        &format!("Síntese de [publicacao:{pub_id}] sem cálculo de prazo."),
    );
    install_provider(app, provider);

    let finished = submit_and_approve_summary(app, firm_id, admin, case_id, "Resumir publicações recentes").await?;
    assert_eq!(finished.status, "completed");
    assert!(
        finished
            .answer_encrypted
            .as_deref()
            .unwrap()
            .starts_with(DRAFT_DISCLAIMER_PREFIX)
    );
    let citations: StoredCitations = finished
        .citations_json_encrypted
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();
    assert!(
        citations
            .citations
            .iter()
            .any(|c| c.ref_key == format!("publicacao:{pub_id}"))
    );
    Ok(())
}

async fn run_sealed_case_summary(
    app: &Application,
    firm_id: i64,
    admin: &User,
    sealed_case_id: i64,
) -> laravel::Result<()> {
    let provider = summary_provider(
        sealed_case_id,
        &format!("Processo restrito [processo:{sealed_case_id}]."),
        &format!("Processo restrito [processo:{sealed_case_id}]."),
    );
    install_provider(app, provider.clone());

    let finished = submit_and_approve_summary(app, firm_id, admin, sealed_case_id, "Resumir processo sigiloso").await?;
    assert_eq!(finished.status, "completed");
    let sent = serialized_requests(&provider);
    assert!(sent.contains("Processo restrito"));
    assert!(!sent.contains("SEGREDO_TITULO_CONFIDENCIAL_XYZ"));
    assert!(!sent.contains("CONTEUDO_SEGREDO_DE_JUSTICA_SECRETO_999"));
    Ok(())
}

async fn seed_case(firm_id: i64, title: &str, is_sealed: bool) -> laravel::Result<LegalCase> {
    create!(LegalCase {
        firm_id,
        title: title.to_string(),
        case_type: "judicial".to_string(),
        status: "active".to_string(),
        is_sealed,
    })
    .await
}

#[laravel::test(app = app_with_workflows_enabled)]
async fn resumo_publicacoes_summarizes_open_case_without_deadlines_and_protects_sealed_case(
    app: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;

    let open_case = seed_case(firm.id, "Ação de Cobrança Aberta", false).await?;
    let pub_open = seed_publication(
        firm.id,
        open_case.id,
        "djen-open-1",
        "Intimação para ciência de despacho.",
    )
    .await?;
    run_open_case_summary(&app, firm.id, &admin, open_case.id, pub_open.id).await?;
    let deadlines = Deadline::query()
        .filter(Deadline::legal_case_id.eq(open_case.id))
        .count()
        .await?;
    assert_eq!(deadlines, 0);

    let sealed_case = seed_case(firm.id, "SEGREDO_TITULO_CONFIDENCIAL_XYZ", true).await?;
    seed_publication(
        firm.id,
        sealed_case.id,
        "djen-sealed-1",
        "CONTEUDO_SEGREDO_DE_JUSTICA_SECRETO_999",
    )
    .await?;
    run_sealed_case_summary(&app, firm.id, &admin, sealed_case.id).await?;
    Ok(())
}
