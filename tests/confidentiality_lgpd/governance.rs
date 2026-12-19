use app::models::firm::WebsiteTransferMechanism;
use app::models::{
    AgentRun, AgentSubtask, Firm, LEVEL_NORMAL, LGPD_MANAGE_PERMISSION, LegalCase, SecurityIncident, User,
    VaultDocument,
};
use app::services::agent_runtime::registry::SubagentType;
use app::services::agent_runtime::tools::execute_tool;
use app::services::agents::{FakeLlmProvider, ToolCall};
use app::services::rag::{self, SearchFilters};
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

use super::setup_fixture;

const EMBEDDING_MODEL: &str = "text-embedding-004";

async fn assert_non_manager_forbidden(app: &Application, lawyer: &User) {
    // Non-admin/non-lgpd.gerir gets 403.
    app.get("/adm/incidentes").acting_as(lawyer).await.assert_status(403);
    app.get("/adm/lgpd/governanca")
        .acting_as(lawyer)
        .await
        .assert_status(403);
}

async fn create_incident(app: &Application, admin: &User, firm_id: i64) -> laravel::Result<SecurityIncident> {
    // Create incident.
    app.post("/adm/incidentes")
        .acting_as(admin)
        .json(json!({
            "title": "Acesso não autorizado em estação",
            "incident_type": "acesso_indevido",
            "detected_at": "2026-12-06T12:00:00Z",
            "systems_affected": "Estação local",
            "data_categories_affected": "Dados cadastrais",
            "estimated_subjects_count": 12,
            "severity": "alto",
            "relevant_risk": true,
            "containment_measures": "Sessões revogadas e senha redefinida."
        }))
        .await
        .assert_redirect();

    let inc = SecurityIncident::query()
        .filter(SecurityIncident::firm_id.eq(firm_id))
        .first()
        .await?
        .expect("incident created");
    assert!(inc.anpd_deadline_at.is_some());
    Ok(inc)
}

async fn assert_cross_firm_incident_hidden(app: &Application, admin_b: &User, inc: &SecurityIncident) {
    // Cross-firm admin gets 404.
    app.get(format!("/adm/incidentes/{}", inc.id))
        .acting_as(admin_b)
        .await
        .assert_status(404);
}

async fn assert_incident_events_append_only(inc: &SecurityIncident) -> laravel::Result<()> {
    // Append-only trigger rejects UPDATE/DELETE on security_incident_events.
    assert!(
        db::query!("UPDATE security_incident_events SET event_type = 'tampered' WHERE incident_id = {inc.id}")
            .update()
            .await
            .is_err()
    );
    Ok(())
}

async fn set_dpo_contact(app: &Application, admin_a: &User) {
    app.get("/adm/lgpd/governanca").acting_as(admin_a).await.assert_ok();
    app.patch("/adm/lgpd/governanca")
        .acting_as(admin_a)
        .json(json!({
            "expected_revision": 1,
            "dpo_name": "Dra. Clara Encarregada",
            "dpo_email": "dpo@alpha-74.test",
            "dpo_phone": "+55 11 99999-0000",
            "ripd_version": "v1.0",
            "ripd_date": "2026-12-06",
            "last_reviewed_on": "2026-12-06"
        }))
        .await
        .assert_redirect();
}

async fn assert_dpo_on_privacy_page(app: &Application) {
    // Governance: set DPO contact and verify it appears on public `/privacidade`.
    let priv_res = app.get("/privacidade").header("host", "alpha-74.test").await;
    priv_res.assert_ok();
    assert!(priv_res.text().contains("Dra. Clara Encarregada"));
}

async fn assert_posture_hides_secrets(app: &Application, admin_a: &User) {
    // Security posture page renders without exposing secrets.
    let posture = app.get("/adm/seguranca/postura").acting_as(admin_a).await;
    posture.assert_ok();
    assert!(!posture.text().contains("totp_secret"));
}

#[laravel::test]
async fn security_incidents_governance_and_posture(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, _lawyer_2, admin_b) = setup_fixture().await?;

    assert_non_manager_forbidden(&app, &lawyer_1).await;
    let inc = create_incident(&app, &admin_a, firm_a.id).await?;
    assert_cross_firm_incident_hidden(&app, &admin_b, &inc).await;
    assert_incident_events_append_only(&inc).await?;
    set_dpo_contact(&app, &admin_a).await;
    assert_dpo_on_privacy_page(&app).await;
    assert_posture_hides_secrets(&app, &admin_a).await;

    let _ = LGPD_MANAGE_PERMISSION;
    Ok(())
}

fn app_with_ai_enabled() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "test-only-synthetic-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

/// Turns on the ERP AI flag for the firm with the transfer and confirmation details it requires.
async fn enable_erp_ai(mut firm: Firm, admin: &User) -> laravel::Result<Firm> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some("Estados Unidos".to_string());
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some("2026-12-06".to_string());
    identity.erp_ai_confirmed_by = Some(admin.id);
    update!(firm {
        public_site_identity: Some(identity),
    })
    .await?;
    Ok(firm)
}

async fn store_case_document(
    firm_id: i64,
    case_id: i64,
    uploader: &User,
    title: &str,
    transcript: &str,
) -> laravel::Result<VaultDocument> {
    let mut doc = vault::store_bytes(
        firm_id,
        NewDocument {
            title,
            kind: "contract",
            legal_case_id: Some(case_id),
            contact_id: None,
            uploaded_by_id: Some(uploader.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4\n%test".to_vec(),
    )
    .await?;
    update!(doc {
        transcript_encrypted: Some(transcript.to_string()),
    })
    .await?;
    Ok(doc)
}

/// Stores the normal, confidential and sigiloso documents with their transcripts, in that order.
async fn store_case_documents(
    firm_id: i64,
    case_id: i64,
    lawyer: &User,
) -> laravel::Result<(VaultDocument, VaultDocument, VaultDocument)> {
    let normal_doc = store_case_document(firm_id, case_id, lawyer, "Doc Normal", "Texto publico do contrato").await?;
    let conf_doc = store_case_document(
        firm_id,
        case_id,
        lawyer,
        "Doc Confidencial",
        "Texto confidencial restrito",
    )
    .await?;
    let sig_doc = store_case_document(firm_id, case_id, lawyer, "Doc Sigiloso", "Texto sigiloso proibido").await?;
    Ok((normal_doc, conf_doc, sig_doc))
}

async fn set_document_levels(conf_doc: &VaultDocument, sig_doc: &VaultDocument) -> laravel::Result<()> {
    let conf_id = conf_doc.id;
    let sig_id = sig_doc.id;
    db::query!("UPDATE vault_documents SET confidentiality_level = 'confidencial' WHERE id = {conf_id}")
        .update()
        .await?;
    db::query!("UPDATE vault_documents SET confidentiality_level = 'sigiloso' WHERE id = {sig_id}")
        .update()
        .await?;
    Ok(())
}

async fn create_agent_run(firm_id: i64, admin_id: i64, case_id: i64) -> laravel::Result<AgentRun> {
    let session = create!(app::models::AgentSession {
        firm_id,
        user_id: admin_id,
        legal_case_id: Some(case_id),
        title_encrypted: "Sessão teste".to_string(),
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;
    let run = create!(app::models::AgentRun {
        firm_id,
        session_id: session.id,
        user_id: admin_id,
        legal_case_id: Some(case_id),
        status: "running".to_string(),
        prompt_encrypted: "Listar documentos".to_string(),
        token_budget: 10000,
        tokens_used: 0,
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(run)
}

async fn create_agent_subtask(firm_id: i64, run: &AgentRun) -> laravel::Result<AgentSubtask> {
    let subtask = create!(app::models::AgentSubtask {
        firm_id,
        run_id: run.id,
        agent_type: "documentos".to_string(),
        status: "running".to_string(),
        objective_encrypted: "Listar".to_string(),
        steps_used: 0,
        tokens_used: 0,
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(subtask)
}

/// Runs the agent tool `list_case_documents` as `user` and returns the rendered result.
async fn list_documents_text(
    user: &User,
    firm_id: i64,
    run: &AgentRun,
    subtask: &AgentSubtask,
    case_id: i64,
    call: &ToolCall,
) -> laravel::Result<String> {
    let provider = FakeLlmProvider;
    let out = execute_tool(
        user,
        firm_id,
        run.id,
        subtask.id,
        SubagentType::Documentos,
        Some(case_id),
        &provider,
        EMBEDDING_MODEL,
        call,
    )
    .await?;
    Ok(out.result.to_string())
}

async fn assert_agent_document_listing(
    lawyer_2: &User,
    admin_a: &User,
    firm_id: i64,
    run: &AgentRun,
    subtask: &AgentSubtask,
    case_id: i64,
) -> laravel::Result<()> {
    let call = ToolCall {
        id: "call-1".to_string(),
        name: "list_case_documents".to_string(),
        arguments: json!({ "case_id": case_id }),
    };

    // Agent tool `list_case_documents`: lawyer_2 (not uploader/team) sees only Doc Normal (not Confidencial, never Sigiloso).
    let txt_l2 = list_documents_text(lawyer_2, firm_id, run, subtask, case_id, &call).await?;
    assert!(txt_l2.contains("Doc Normal"));
    assert!(!txt_l2.contains("Doc Confidencial"));
    assert!(!txt_l2.contains("Doc Sigiloso"));

    // Admin sees Normal and Confidencial, but NEVER Sigiloso in agent output.
    let txt_admin = list_documents_text(admin_a, firm_id, run, subtask, case_id, &call).await?;
    assert!(txt_admin.contains("Doc Normal"));
    assert!(txt_admin.contains("Doc Confidencial"));
    assert!(!txt_admin.contains("Doc Sigiloso"));
    Ok(())
}

async fn assert_rag_indexing(
    firm_id: i64,
    normal_doc: &VaultDocument,
    conf_doc: &VaultDocument,
    sig_doc: &VaultDocument,
) -> laravel::Result<()> {
    // RAG indexing: sigiloso returns 0 chunks and indexes nothing; normal & confidencial index.
    let provider = FakeLlmProvider;
    assert_eq!(
        rag::index_vault_document(firm_id, normal_doc.id, &provider, EMBEDDING_MODEL, 1536).await?,
        1
    );
    assert_eq!(
        rag::index_vault_document(firm_id, conf_doc.id, &provider, EMBEDDING_MODEL, 1536).await?,
        1
    );
    assert_eq!(
        rag::index_vault_document(firm_id, sig_doc.id, &provider, EMBEDDING_MODEL, 1536).await?,
        0
    );
    Ok(())
}

async fn assert_lawyer_rag_search(
    lawyer_2: &User,
    firm_id: i64,
    normal_doc: &VaultDocument,
    conf_doc: &VaultDocument,
    sig_doc: &VaultDocument,
) -> laravel::Result<()> {
    // RAG search as lawyer_2: only sees Doc Normal, never Doc Confidencial or Doc Sigiloso.
    let provider = FakeLlmProvider;
    let hits_l2 = rag::search(
        lawyer_2,
        firm_id,
        &provider,
        EMBEDDING_MODEL,
        1536,
        "texto",
        SearchFilters::default(),
    )
    .await?;
    assert!(hits_l2.iter().any(|h| h.source_id == normal_doc.id));
    assert!(!hits_l2.iter().any(|h| h.source_id == conf_doc.id));
    assert!(!hits_l2.iter().any(|h| h.source_id == sig_doc.id));
    Ok(())
}

async fn assert_admin_rag_search(
    admin_a: &User,
    firm_id: i64,
    normal_doc: &VaultDocument,
    conf_doc: &VaultDocument,
    sig_doc: &VaultDocument,
) -> laravel::Result<()> {
    // RAG search as admin_a: sees Doc Normal & Doc Confidencial, never Doc Sigiloso.
    let provider = FakeLlmProvider;
    let hits_admin = rag::search(
        admin_a,
        firm_id,
        &provider,
        EMBEDDING_MODEL,
        1536,
        "texto",
        SearchFilters::default(),
    )
    .await?;
    assert!(hits_admin.iter().any(|h| h.source_id == normal_doc.id));
    assert!(hits_admin.iter().any(|h| h.source_id == conf_doc.id));
    assert!(!hits_admin.iter().any(|h| h.source_id == sig_doc.id));
    Ok(())
}

#[laravel::test(app = app_with_ai_enabled)]
async fn rag_and_agent_tools_enforce_document_confidentiality_and_exclude_sigiloso(
    _: Application,
) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, _admin_b) = setup_fixture().await?;
    let firm_a = enable_erp_ai(firm_a, &admin_a).await?;

    let normal_case = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Caso Normal com Docs",
        responsible_user_id: lawyer_1.id,
        confidentiality_level: LEVEL_NORMAL.to_string(),
    })
    .await?;

    let (normal_doc, conf_doc, sig_doc) = store_case_documents(firm_a.id, normal_case.id, &lawyer_1).await?;
    set_document_levels(&conf_doc, &sig_doc).await?;

    let run = create_agent_run(firm_a.id, admin_a.id, normal_case.id).await?;
    let subtask = create_agent_subtask(firm_a.id, &run).await?;
    assert_agent_document_listing(&lawyer_2, &admin_a, firm_a.id, &run, &subtask, normal_case.id).await?;

    assert_rag_indexing(firm_a.id, &normal_doc, &conf_doc, &sig_doc).await?;
    assert_lawyer_rag_search(&lawyer_2, firm_a.id, &normal_doc, &conf_doc, &sig_doc).await?;
    assert_admin_rag_search(&admin_a, firm_a.id, &normal_doc, &conf_doc, &sig_doc).await?;

    Ok(())
}
