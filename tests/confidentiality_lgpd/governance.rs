use app::models::{LEVEL_NORMAL, LGPD_MANAGE_PERMISSION, LegalCase, SecurityIncident};
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::setup_fixture;

#[laravel::test]
async fn security_incidents_governance_and_posture(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, _lawyer_2, admin_b) = setup_fixture().await?;

    // Non-admin/non-lgpd.gerir gets 403.
    app.get("/adm/incidentes").acting_as(&lawyer_1).await.assert_status(403);
    app.get("/adm/lgpd/governanca")
        .acting_as(&lawyer_1)
        .await
        .assert_status(403);

    // Create incident.
    app.post("/adm/incidentes")
        .acting_as(&admin_a)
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
        .filter(SecurityIncident::firm_id.eq(firm_a.id))
        .first()
        .await?
        .expect("incident created");
    assert!(inc.anpd_deadline_at.is_some());

    // Cross-firm admin gets 404.
    app.get(format!("/adm/incidentes/{}", inc.id))
        .acting_as(&admin_b)
        .await
        .assert_status(404);

    // Append-only trigger rejects UPDATE/DELETE on security_incident_events.
    assert!(
        db::query!("UPDATE security_incident_events SET event_type = 'tampered' WHERE incident_id = {inc.id}")
            .update()
            .await
            .is_err()
    );

    // Governance: set DPO contact and verify it appears on public `/privacidade`.
    app.get("/adm/lgpd/governanca").acting_as(&admin_a).await.assert_ok();
    app.patch("/adm/lgpd/governanca")
        .acting_as(&admin_a)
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

    let priv_res = app.get("/privacidade").header("host", "alpha-74.test").await;
    priv_res.assert_ok();
    assert!(priv_res.text().contains("Dra. Clara Encarregada"));

    // Security posture page renders without exposing secrets.
    let posture = app.get("/adm/seguranca/postura").acting_as(&admin_a).await;
    posture.assert_ok();
    assert!(!posture.text().contains("totp_secret"));

    let _ = LGPD_MANAGE_PERMISSION;
    Ok(())
}

fn app_with_ai_enabled() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "test-only-synthetic-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

#[laravel::test(app = app_with_ai_enabled)]
async fn rag_and_agent_tools_enforce_document_confidentiality_and_exclude_sigiloso(
    _: Application,
) -> laravel::Result<()> {
    use app::models::firm::WebsiteTransferMechanism;
    use app::services::agent_runtime::registry::SubagentType;
    use app::services::agent_runtime::tools::execute_tool;
    use app::services::agents::{FakeLlmProvider, ToolCall};
    use app::services::rag::{self, SearchFilters};
    use laravel::model::update;

    let (mut firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, _admin_b) = setup_fixture().await?;
    let mut identity = firm_a.public_site_identity.clone().unwrap_or_default();
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some("Estados Unidos".to_string());
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some("2026-12-06".to_string());
    identity.erp_ai_confirmed_by = Some(admin_a.id);
    update!(firm_a {
        public_site_identity: Some(identity),
    })
    .await?;

    let normal_case = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Caso Normal com Docs",
        responsible_user_id: lawyer_1.id,
        confidentiality_level: LEVEL_NORMAL.to_string(),
    })
    .await?;

    let mut normal_doc = vault::store_bytes(
        firm_a.id,
        NewDocument {
            title: "Doc Normal",
            kind: "contract",
            legal_case_id: Some(normal_case.id),
            contact_id: None,
            uploaded_by_id: Some(lawyer_1.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4\n%test".to_vec(),
    )
    .await?;
    let mut conf_doc = vault::store_bytes(
        firm_a.id,
        NewDocument {
            title: "Doc Confidencial",
            kind: "contract",
            legal_case_id: Some(normal_case.id),
            contact_id: None,
            uploaded_by_id: Some(lawyer_1.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4\n%test".to_vec(),
    )
    .await?;
    let mut sig_doc = vault::store_bytes(
        firm_a.id,
        NewDocument {
            title: "Doc Sigiloso",
            kind: "contract",
            legal_case_id: Some(normal_case.id),
            contact_id: None,
            uploaded_by_id: Some(lawyer_1.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4\n%test".to_vec(),
    )
    .await?;

    update!(normal_doc {
        transcript_encrypted: Some("Texto publico do contrato".to_string()),
    })
    .await?;
    update!(conf_doc {
        transcript_encrypted: Some("Texto confidencial restrito".to_string()),
    })
    .await?;
    update!(sig_doc {
        transcript_encrypted: Some("Texto sigiloso proibido".to_string()),
    })
    .await?;

    let conf_id = conf_doc.id;
    let sig_id = sig_doc.id;
    db::query!("UPDATE vault_documents SET confidentiality_level = 'confidencial' WHERE id = {conf_id}")
        .update()
        .await?;
    db::query!("UPDATE vault_documents SET confidentiality_level = 'sigiloso' WHERE id = {sig_id}")
        .update()
        .await?;

    let provider = FakeLlmProvider;
    let model = "text-embedding-004";
    let call = ToolCall {
        id: "call-1".to_string(),
        name: "list_case_documents".to_string(),
        arguments: json!({ "case_id": normal_case.id }),
    };

    let session = create!(app::models::AgentSession {
        firm_id: firm_a.id,
        user_id: admin_a.id,
        legal_case_id: Some(normal_case.id),
        title_encrypted: "Sessão teste".to_string(),
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;
    let run = create!(app::models::AgentRun {
        firm_id: firm_a.id,
        session_id: session.id,
        user_id: admin_a.id,
        legal_case_id: Some(normal_case.id),
        status: "running".to_string(),
        prompt_encrypted: "Listar documentos".to_string(),
        token_budget: 10000,
        tokens_used: 0,
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;
    let subtask = create!(app::models::AgentSubtask {
        firm_id: firm_a.id,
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

    // Agent tool `list_case_documents`: lawyer_2 (not uploader/team) sees only Doc Normal (not Confidencial, never Sigiloso).
    let out_l2 = execute_tool(
        &lawyer_2,
        firm_a.id,
        run.id,
        subtask.id,
        SubagentType::Documentos,
        Some(normal_case.id),
        &provider,
        model,
        &call,
    )
    .await?;
    let txt_l2 = out_l2.result.to_string();
    assert!(txt_l2.contains("Doc Normal"));
    assert!(!txt_l2.contains("Doc Confidencial"));
    assert!(!txt_l2.contains("Doc Sigiloso"));

    // Admin sees Normal and Confidencial, but NEVER Sigiloso in agent output.
    let out_admin = execute_tool(
        &admin_a,
        firm_a.id,
        run.id,
        subtask.id,
        SubagentType::Documentos,
        Some(normal_case.id),
        &provider,
        model,
        &call,
    )
    .await?;
    let txt_admin = out_admin.result.to_string();
    assert!(txt_admin.contains("Doc Normal"));
    assert!(txt_admin.contains("Doc Confidencial"));
    assert!(!txt_admin.contains("Doc Sigiloso"));

    // RAG indexing: sigiloso returns 0 chunks and indexes nothing; normal & confidencial index.
    assert_eq!(
        rag::index_vault_document(firm_a.id, normal_doc.id, &provider, model, 1536).await?,
        1
    );
    assert_eq!(
        rag::index_vault_document(firm_a.id, conf_id, &provider, model, 1536).await?,
        1
    );
    assert_eq!(
        rag::index_vault_document(firm_a.id, sig_id, &provider, model, 1536).await?,
        0
    );

    // RAG search as lawyer_2: only sees Doc Normal, never Doc Confidencial or Doc Sigiloso.
    let hits_l2 = rag::search(
        &lawyer_2,
        firm_a.id,
        &provider,
        model,
        1536,
        "texto",
        SearchFilters::default(),
    )
    .await?;
    assert!(hits_l2.iter().any(|h| h.source_id == normal_doc.id));
    assert!(!hits_l2.iter().any(|h| h.source_id == conf_id));
    assert!(!hits_l2.iter().any(|h| h.source_id == sig_id));

    // RAG search as admin_a: sees Doc Normal & Doc Confidencial, never Doc Sigiloso.
    let hits_admin = rag::search(
        &admin_a,
        firm_a.id,
        &provider,
        model,
        1536,
        "texto",
        SearchFilters::default(),
    )
    .await?;
    assert!(hits_admin.iter().any(|h| h.source_id == normal_doc.id));
    assert!(hits_admin.iter().any(|h| h.source_id == conf_id));
    assert!(!hits_admin.iter().any(|h| h.source_id == sig_id));

    Ok(())
}
