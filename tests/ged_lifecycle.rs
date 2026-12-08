use app::config::filesystems::VAULT_DISK;
use app::models::{
    Contact, Firm, FirmUser, LegalCase, Profile, User, VaultDisposalTerm, VaultDocument, VaultDocumentLifecycleLog,
    VaultDocumentVersion,
};
use app::seeders;
use app::services::ged::{self, TransitionInput};
use app::services::lgpd_requests::export::build_contact_export_package;
use app::services::sod::{self, SodRule};
use app::services::vault::{self, NewDocument};
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::{db, storage};
use serde_json::json;
use sha2::Digest;

const PDF_V1: &[u8] = b"%PDF-1.7\nGED version 1\n%%EOF";
const PDF_V2: &[u8] = b"%PDF-1.7\nGED version 2 updated\n%%EOF";

struct Fixture {
    firm: Firm,
    admin: User,
    second_admin: User,
    collaborator: User,
    foreign_firm: Firm,
    foreign_admin: User,
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

async fn fixture(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user_by_email("admin@gammarogoncalves.com.br").await?;
    let collaborator = user_by_email("colaborador@gammarogoncalves.com.br").await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;

    let second_admin = create!(User::factory() {
        name: "Segunda Administradora",
        email: "admin2-ged@gammarogoncalves.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: second_admin.id,
        profile_id: admin_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    let foreign_firm = create!(Firm::factory() {
        name: "Outro Escritório GED",
        slug: "outro-escritorio-ged",
    })
    .await?;
    let foreign_admin = create!(User::factory() {
        name: "Admin Externo GED",
        email: "admin-ged@outro.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: foreign_firm.id,
        user_id: foreign_admin.id,
        profile_id: admin_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    Ok(Fixture {
        firm,
        admin,
        second_admin,
        collaborator,
        foreign_firm,
        foreign_admin,
    })
}

#[laravel::test]
async fn lifecycle_transitions_review_gate_outside_signing_and_terminal_rejection(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Minuta de Contrato",
            kind: "contract",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_V1.to_vec(),
    )
    .await?;
    assert_eq!(doc.lifecycle_state, "arquivado");
    assert_eq!(doc.current_version_number, 1);

    db::query!(
        "UPDATE vault_documents SET lifecycle_state = 'solicitado', requires_review = TRUE
         WHERE firm_id = {f.firm.id} AND id = {doc.id}"
    )
    .update()
    .await?;

    // Cannot skip review when requires_review = true
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .json(json!({
            "to_state": "arquivado",
            "expected_revision": doc.revision,
        }))
        .await
        .assert_status(422);

    // solicitado -> rascunho
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.admin)
        .json(json!({ "to_state": "rascunho", "expected_revision": 1 }))
        .await
        .assert_status(302);

    // rascunho -> aprovado refused when requires_review = true
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .header("accept", "application/json")
        .json(json!({ "to_state": "aprovado", "expected_revision": 2 }))
        .await
        .assert_status(422);

    // rascunho -> em_revisao
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.admin)
        .json(json!({ "to_state": "em_revisao", "expected_revision": 2 }))
        .await
        .assert_status(302);

    // SoD: author (admin) cannot approve own draft when firm has >1 approver
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .json(json!({ "to_state": "aprovado", "expected_revision": 3 }))
        .await
        .assert_status(422);

    // Second admin can approve
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .json(json!({ "to_state": "aprovado", "expected_revision": 3 }))
        .await
        .assert_status(302);

    // aprovado -> em_assinatura
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .json(json!({ "to_state": "em_assinatura", "expected_revision": 4 }))
        .await
        .assert_status(302);

    // em_assinatura -> assinado without justification is refused
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .header("accept", "application/json")
        .json(json!({ "to_state": "assinado", "expected_revision": 5, "outside_platform_signed": true }))
        .await
        .assert_status(422);

    // em_assinatura -> assinado with justification succeeds
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .json(json!({
            "to_state": "assinado",
            "expected_revision": 5,
            "outside_platform_signed": true,
            "reason": "Assinado presencialmente no cartório"
        }))
        .await
        .assert_status(302);

    // Stale-tab revision guard returns 409
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .json(json!({ "to_state": "arquivado", "expected_revision": 5 }))
        .await
        .assert_status(409);

    // Cannot transition directly to descartado
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .header("accept", "application/json")
        .json(json!({ "to_state": "descartado", "expected_revision": 6 }))
        .await
        .assert_status(422);

    // assinado -> arquivado
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .json(json!({ "to_state": "arquivado", "expected_revision": 6 }))
        .await
        .assert_status(302);

    // Append-only trigger on lifecycle logs blocks UPDATE/DELETE
    let update_log = db::query!(
        "UPDATE vault_document_lifecycle_logs SET to_state = 'rascunho' WHERE firm_id = {f.firm.id} AND document_id = {doc.id}"
    )
    .update()
    .await;
    assert!(update_log.is_err());

    // Terminal state descartado rejects any replay
    db::query!(
        "UPDATE vault_documents SET lifecycle_state = 'descartado' WHERE firm_id = {f.firm.id} AND id = {doc.id}"
    )
    .update()
    .await?;
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .header("accept", "application/json")
        .json(json!({ "to_state": "arquivado", "expected_revision": 7 }))
        .await
        .assert_status(422);

    // SoD override allows author to approve when relaxed
    sod::relax_rule(
        f.firm.id,
        f.admin.id,
        SodRule::DocumentApprove,
        "Escritório em plantão com único aprovador disponível",
    )
    .await?;
    let doc2 = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Rascunho com Override",
            kind: "petition",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_V1.to_vec(),
    )
    .await?;
    db::query!(
        "UPDATE vault_documents SET lifecycle_state = 'em_revisao', draft_author_id = {f.admin.id}
         WHERE firm_id = {f.firm.id} AND id = {doc2.id}"
    )
    .update()
    .await?;
    let approved = Box::pin(ged::transition_document(
        f.firm.id,
        doc2.id,
        f.admin.id,
        TransitionInput {
            to_state: "aprovado",
            expected_revision: doc2.revision,
            reason: None,
            outside_platform_signed: false,
            via_signing_flow: false,
        },
    ))
    .await?;
    assert_eq!(approved.lifecycle_state, "aprovado");

    Ok(())
}

#[laravel::test]
async fn requires_review_cannot_start_in_arquivado(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;

    // Finding 5: requires_review = true cannot start in arquivado (422), must start in solicitado or rascunho
    app.post("/erp/juridico/documentos")
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .form([
            ("title", "Doc Revisão Inválida"),
            ("kind", "contract"),
            ("lifecycle_state", "arquivado"),
            ("requires_review", "true"),
        ])
        .attach("file", Attachment::from_data(PDF_V1.to_vec(), "rev.pdf"))
        .await
        .assert_status(422);

    app.post("/erp/juridico/documentos")
        .acting_as(&f.admin)
        .form([
            ("title", "Doc Revisão Rascunho"),
            ("kind", "contract"),
            ("lifecycle_state", "rascunho"),
            ("requires_review", "true"),
        ])
        .attach("file", Attachment::from_data(PDF_V1.to_vec(), "rev.pdf"))
        .await
        .assert_status(302);

    Ok(())
}

#[laravel::test]
async fn versioning_restore_integrity_check_and_tamper_detection(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Petição Versionada",
            kind: "petition",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_V1.to_vec(),
    )
    .await?;

    // Upload v2
    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .form([
            ("expected_revision", doc.revision.to_string().as_str()),
            ("change_note", "Revisão de fatos"),
        ])
        .attach("file", Attachment::from_data(PDF_V2.to_vec(), "v2.pdf"))
        .await
        .assert_status(302);

    let versions = VaultDocumentVersion::query()
        .filter(VaultDocumentVersion::firm_id.eq(f.firm.id) & VaultDocumentVersion::document_id.eq(doc.id))
        .order_by(VaultDocumentVersion::version_number.asc())
        .get()
        .await?;
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].sha256, hex::encode(sha2::Sha256::digest(PDF_V1)));
    assert_eq!(versions[1].sha256, hex::encode(sha2::Sha256::digest(PDF_V2)));

    // Old version v1 is still downloadable and decrypts to PDF_V1
    let dl_v1 = app
        .get(format!(
            "/erp/juridico/documentos/{}/versoes/{}",
            doc.id, versions[0].id
        ))
        .acting_as(&f.admin)
        .await;
    dl_v1.assert_status(200);
    assert_eq!(dl_v1.text().as_bytes(), PDF_V1);

    // Restoring v1 creates a new version v3
    let updated_doc = VaultDocument::find_or_fail(doc.id).await?;
    app.post(format!(
        "/erp/juridico/documentos/{}/versoes/{}/restaurar",
        doc.id, versions[0].id
    ))
    .acting_as(&f.admin)
    .json(json!({ "expected_revision": updated_doc.revision }))
    .await
    .assert_status(302);

    let after_restore = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(after_restore.current_version_number, 3);
    assert_eq!(after_restore.sha256, hex::encode(sha2::Sha256::digest(PDF_V1)));

    // Finding 1: title remains decryptable after v2 upload, v1 restore, and listing
    assert_eq!(vault::title(&after_restore)?, "Petição Versionada");
    app.get("/erp/juridico/documentos")
        .acting_as(&f.admin)
        .await
        .assert_status(200);

    // Verify integrity succeeds on intact file
    app.post(format!("/erp/juridico/documentos/{}/verificar-integridade", doc.id))
        .acting_as(&f.admin)
        .await
        .assert_status(302);
    let checked = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(checked.last_integrity_status.as_deref(), Some("ok"));

    // Tamper stored ciphertext on disk and verify integrity detects it
    storage::disk(VAULT_DISK)?
        .put(&checked.storage_path, b"ACTAZVLT\x01tampered-bytes".to_vec())
        .await?;
    app.post(format!("/erp/juridico/documentos/{}/verificar-integridade", doc.id))
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .await
        .assert_status(422);
    let corrupted = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(corrupted.last_integrity_status.as_deref(), Some("corrupted"));

    Ok(())
}

#[laravel::test]
async fn digitization_metadata_and_lgpd_export_respect_sigiloso(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm.id,
        name: "Titular Digitalizado",
    })
    .await?;

    // Missing digitization fields when origin = digitalizado is rejected
    app.post("/erp/juridico/documentos")
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .form([
            ("title", "Doc Sem Metadados"),
            ("kind", "contract"),
            ("document_origin", "digitalizado"),
        ])
        .attach("file", Attachment::from_data(PDF_V1.to_vec(), "scan.pdf"))
        .await
        .assert_status(422);

    // Valid digitalizado upload
    app.post("/erp/juridico/documentos")
        .acting_as(&f.admin)
        .form([
            ("title", "Contrato Digitalizado"),
            ("kind", "contract"),
            ("contact_id", contact.id.to_string().as_str()),
            ("document_origin", "digitalizado"),
            ("digitized_at", "2026-12-01"),
            ("digitized_by_name", "Maria Silva"),
            ("digitization_document_type", "Contrato de Honorários"),
            ("digitization_process", "Scanner 300dpi colorido"),
        ])
        .attach("file", Attachment::from_data(PDF_V1.to_vec(), "scan.pdf"))
        .await
        .assert_status(302);

    // Also add a sigiloso document for the same contact (must be excluded from LGPD export)
    let sigiloso_doc = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Documento Sigiloso",
            kind: "evidence",
            legal_case_id: None,
            contact_id: Some(contact.id),
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_V1.to_vec(),
    )
    .await?;
    db::query!(
        "UPDATE vault_documents SET confidentiality_level = 'sigiloso' WHERE firm_id = {f.firm.id} AND id = {sigiloso_doc.id}"
    )
    .update()
    .await?;

    let pkg = build_contact_export_package(f.firm.id, contact.id).await?;
    assert_eq!(pkg.vault_documents.len(), 1);
    assert_eq!(pkg.vault_documents[0].document_origin, "digitalizado");
    assert_eq!(
        pkg.vault_documents[0].digitization_document_type.as_deref(),
        Some("Contrato de Honorários")
    );

    Ok(())
}

#[laravel::test]
async fn retention_policy_floor_case_close_legal_hold_and_two_person_disposal(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;

    // Cannot shorten below legal floor (5 years for contract)
    app.post("/adm/eliminacao-documentos/politicas")
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .json(json!({ "document_kind": "contract", "retention_years": 2 }))
        .await
        .assert_status(422);

    // Can lengthen above floor
    app.post("/adm/eliminacao-documentos/politicas")
        .acting_as(&f.admin)
        .json(json!({ "document_kind": "contract", "retention_years": 7 }))
        .await
        .assert_status(302);

    // Case-linked document gets retention_ends_on when case closes
    let legal_case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        status: "active",
    })
    .await?;
    let case_doc = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Prova do Processo",
            kind: "evidence",
            legal_case_id: Some(legal_case.id),
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_V1.to_vec(),
    )
    .await?;
    assert!(case_doc.retention_ends_on.is_none());

    // Simulate case close 6 years ago so document becomes due
    let closed_on: laravel::time::civil::Date = "2020-01-10".parse().unwrap();
    db::transaction(async |tx| {
        tx.query("UPDATE legal_cases SET status = 'closed', closed_on = $1 WHERE firm_id = $2 AND id = $3")
            .bind(closed_on)
            .bind(f.firm.id)
            .bind(legal_case.id)
            .update()
            .await?;
        ged::recompute_case_documents_retention_in(tx, f.firm.id, legal_case.id, "closed", Some(closed_on)).await
    })
    .await?;

    let refreshed = VaultDocument::find_or_fail(case_doc.id).await?;
    assert_eq!(refreshed.retention_ends_on, Some("2025-01-10".parse().unwrap()));

    // Legal hold blocks disposal request
    app.post(format!("/erp/juridico/documentos/{}/bloqueio-legal", case_doc.id))
        .acting_as(&f.admin)
        .json(json!({
            "hold": true,
            "expected_revision": refreshed.revision,
            "reason": "Ação rescisória em curso"
        }))
        .await
        .assert_status(302);

    app.post("/adm/eliminacao-documentos/solicitar")
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .json(json!({
            "document_ids": [case_doc.id],
            "reason": "Prazo encerrado"
        }))
        .await
        .assert_status(422);

    // Release legal hold
    let held = VaultDocument::find_or_fail(case_doc.id).await?;
    app.post(format!("/erp/juridico/documentos/{}/bloqueio-legal", case_doc.id))
        .acting_as(&f.admin)
        .json(json!({
            "hold": false,
            "expected_revision": held.revision,
        }))
        .await
        .assert_status(302);

    // Request disposal as admin
    app.post("/adm/eliminacao-documentos/solicitar")
        .acting_as(&f.admin)
        .json(json!({
            "document_ids": [case_doc.id],
            "reason": "Eliminação ordinária após 5 anos"
        }))
        .await
        .assert_status(302);

    let req_id: i64 =
        db::query!("SELECT id FROM vault_disposal_requests WHERE firm_id = {f.firm.id} ORDER BY id DESC LIMIT 1")
            .scalar::<i64>()
            .await?
            .unwrap();

    // Requester cannot approve own request (two-person SoD)
    app.post(format!("/adm/eliminacao-documentos/{req_id}/aprovar"))
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .json(json!({ "expected_revision": 1 }))
        .await
        .assert_status(422);

    // Second admin approves disposal
    let old_path = refreshed.storage_path.clone();
    app.post(format!("/adm/eliminacao-documentos/{req_id}/aprovar"))
        .acting_as(&f.second_admin)
        .json(json!({ "expected_revision": 1, "decision_note": "Conferido e aprovado" }))
        .await
        .assert_status(302);

    // Verify disposal term written, object deleted, lifecycle log kept
    let term = VaultDisposalTerm::query()
        .filter(VaultDisposalTerm::firm_id.eq(f.firm.id))
        .first()
        .await?
        .expect("disposal term");
    assert_eq!(term.disposal_request_id, req_id);
    assert!(!storage::disk(VAULT_DISK)?.exists(&old_path).await?);

    let disposed = VaultDocument::find_or_fail(case_doc.id).await?;
    assert_eq!(disposed.lifecycle_state, "descartado");
    assert!(disposed.erased_at.is_some());

    let logs = VaultDocumentLifecycleLog::query()
        .filter(
            VaultDocumentLifecycleLog::firm_id.eq(f.firm.id) & VaultDocumentLifecycleLog::document_id.eq(case_doc.id),
        )
        .get()
        .await?;
    assert!(logs.iter().any(|l| l.to_state == "descartado"));

    Ok(())
}

#[laravel::test]
async fn disposed_documents_ignore_digitization_and_integrity_updates(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Doc Descartado",
            kind: "other",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_V1.to_vec(),
    )
    .await?;
    db::query!(
        "UPDATE vault_documents SET lifecycle_state = 'descartado', erased_at = now()
         WHERE firm_id = {f.firm.id} AND id = {doc.id}"
    )
    .update()
    .await?;

    // Finding 6: save_digitization_metadata and verify_integrity do not mutate descartado/erased rows
    ged::save_digitization_metadata(
        f.firm.id,
        doc.id,
        ged::DigitizationInput {
            document_origin: "digitalizado",
            digitized_at: Some("2026-12-01".parse().unwrap()),
            digitized_by_name: Some("Teste"),
            digitization_document_type: Some("Prova"),
            digitization_process: Some("Scanner"),
        },
    )
    .await?;
    let disposed = VaultDocument::find_or_fail(doc.id).await?;
    let _ = ged::verify_integrity(f.firm.id, &disposed, f.admin.id).await?;
    let still_disposed = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(still_disposed.lifecycle_state, "descartado");
    assert!(still_disposed.digitized_at.is_none());
    assert!(still_disposed.last_integrity_status.is_none());

    Ok(())
}

#[laravel::test]
async fn cross_firm_404_and_permission_403_guards(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Doc Restrito",
            kind: "other",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_V1.to_vec(),
    )
    .await?;

    // Cross-firm returns 404
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.foreign_admin)
        .json(json!({ "to_state": "retencao", "expected_revision": doc.revision }))
        .await
        .assert_status(404);

    // Collaborator without documentos.gerir_ciclo / documentos.descartar gets 403
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.collaborator)
        .json(json!({ "to_state": "retencao", "expected_revision": doc.revision }))
        .await
        .assert_status(403);

    app.get("/adm/eliminacao-documentos")
        .acting_as(&f.collaborator)
        .await
        .assert_status(403);

    Ok(())
}

#[laravel::test]
async fn version_replacement_state_gate_and_reabrir_transition(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Documento Controlado",
            kind: "contract",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_V1.to_vec(),
    )
    .await?;

    // arquivado without requires_review: keeps arquivado and logs
    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .form([("expected_revision", doc.revision.to_string().as_str())])
        .attach("file", Attachment::from_data(PDF_V2.to_vec(), "v2.pdf"))
        .await
        .assert_status(302);
    let d2 = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(d2.lifecycle_state, "arquivado");

    // arquivado with requires_review = true: moves to rascunho and logs
    db::query!("UPDATE vault_documents SET requires_review = TRUE WHERE firm_id = {f.firm.id} AND id = {doc.id}")
        .update()
        .await?;
    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .form([("expected_revision", d2.revision.to_string().as_str())])
        .attach("file", Attachment::from_data(PDF_V1.to_vec(), "v3.pdf"))
        .await
        .assert_status(302);
    let d3 = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(d3.lifecycle_state, "rascunho");

    // Move through em_revisao -> aprovado -> em_assinatura -> assinado
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.admin)
        .json(json!({ "to_state": "em_revisao", "expected_revision": d3.revision }))
        .await
        .assert_status(302);
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .json(json!({ "to_state": "aprovado", "expected_revision": d3.revision + 1 }))
        .await
        .assert_status(302);

    // Blocked in aprovado
    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .form([("expected_revision", (d3.revision + 2).to_string().as_str())])
        .attach("file", Attachment::from_data(PDF_V2.to_vec(), "blocked.pdf"))
        .await
        .assert_status(422);

    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .json(json!({ "to_state": "em_assinatura", "expected_revision": d3.revision + 2 }))
        .await
        .assert_status(302);

    // Blocked in em_assinatura
    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .form([("expected_revision", (d3.revision + 3).to_string().as_str())])
        .attach("file", Attachment::from_data(PDF_V2.to_vec(), "blocked.pdf"))
        .await
        .assert_status(422);

    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .json(json!({
            "to_state": "assinado",
            "expected_revision": d3.revision + 3,
            "outside_platform_signed": true,
            "reason": "Assinado em cartório"
        }))
        .await
        .assert_status(302);

    // Blocked in assinado
    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .form([("expected_revision", (d3.revision + 4).to_string().as_str())])
        .attach("file", Attachment::from_data(PDF_V2.to_vec(), "blocked.pdf"))
        .await
        .assert_status(422);

    // reabrir from assinado requires signed_justification
    app.post(format!("/erp/juridico/documentos/{}/reabrir", doc.id))
        .acting_as(&f.second_admin)
        .header("accept", "application/json")
        .json(json!({
            "expected_revision": d3.revision + 4,
            "reason": "Aditivo necessário"
        }))
        .await
        .assert_status(422);

    // reabrir from assinado with reason + signed_justification succeeds and allows new version
    app.post(format!("/erp/juridico/documentos/{}/reabrir", doc.id))
        .acting_as(&f.second_admin)
        .json(json!({
            "expected_revision": d3.revision + 4,
            "reason": "Aditivo necessário",
            "signed_justification": "Partes concordaram em substituir minuta"
        }))
        .await
        .assert_status(302);
    let reopened = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(reopened.lifecycle_state, "rascunho");

    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .form([("expected_revision", reopened.revision.to_string().as_str())])
        .attach("file", Attachment::from_data(PDF_V2.to_vec(), "v4.pdf"))
        .await
        .assert_status(302);

    Ok(())
}

#[laravel::test]
async fn due_documents_redact_inaccessible_confidencial_and_sigiloso_titles(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;

    // Create a user with documentos.descartar + law.vault.view but WITHOUT confidencial.ver_todos / law.cases.all.view
    let profile = create!(Profile {
        name: "Descarte Restrito".to_string(),
        label_pt: "Descarte Restrito".to_string(),
        description: "Pode descartar sem ver confidenciais".to_string(),
    })
    .await?;
    db::query!(
        "INSERT INTO profile_permission (profile_id, permission_id)
         SELECT {profile.id}, id FROM permissions WHERE key IN ('documentos.descartar', 'law.vault.view')"
    )
    .insert()
    .await?;
    let disposal_user = create!(User::factory() {
        name: "Operador Descarte",
        email: "descarte-restrito@gammarogoncalves.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: f.firm.id,
        user_id: disposal_user.id,
        profile_id: profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    let secret_title = "Segredo Confidencial Ultrassecreto";
    let doc = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: secret_title,
            kind: "other",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_V1.to_vec(),
    )
    .await?;
    db::query!(
        "UPDATE vault_documents
         SET confidentiality_level = 'confidencial', retention_ends_on = '2024-01-01'
         WHERE firm_id = {f.firm.id} AND id = {doc.id}"
    )
    .update()
    .await?;

    let today: laravel::time::civil::Date = "2026-12-06".parse().unwrap();
    let due = ged::list_due_documents(f.firm.id, &disposal_user, today).await?;
    let item = due.iter().find(|d| d.id == doc.id).expect("due doc present");
    assert_eq!(item.title, format!("Documento restrito #{}", doc.id));

    let page = app.get("/adm/eliminacao-documentos").acting_as(&disposal_user).await;
    page.assert_status(200);
    assert!(!page.text().contains(secret_title));
    assert!(page.text().contains(&format!("Documento restrito #{}", doc.id)));

    Ok(())
}

#[laravel::test]
async fn small_firm_single_approver_logs_sod_small_firm_relaxed(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;

    let doc = vault::store_bytes(
        f.foreign_firm.id,
        NewDocument {
            title: "Minuta Solo",
            kind: "contract",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.foreign_admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_V1.to_vec(),
    )
    .await?;
    db::query!(
        "UPDATE vault_documents SET lifecycle_state = 'em_revisao', draft_author_id = {f.foreign_admin.id}
         WHERE firm_id = {f.foreign_firm.id} AND id = {doc.id}"
    )
    .update()
    .await?;

    ged::transition_document(
        f.foreign_firm.id,
        doc.id,
        f.foreign_admin.id,
        TransitionInput {
            to_state: "aprovado",
            expected_revision: doc.revision,
            reason: None,
            outside_platform_signed: false,
            via_signing_flow: false,
        },
    )
    .await?;

    let logged = db::query!(
        "SELECT EXISTS(
            SELECT 1 FROM activity_log
            WHERE firm_id = {f.foreign_firm.id}
              AND action = 'sod.small_firm_relaxed'
              AND subject_id = {doc.id}
         )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    assert!(logged);

    Ok(())
}

#[laravel::test]
async fn rotate_keys_preserves_multiversion_titles_and_content(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Documento Rotação",
            kind: "contract",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_V1.to_vec(),
    )
    .await?;

    let v2 = Box::pin(ged::upload_new_version(
        f.firm.id,
        doc.id,
        f.admin.id,
        doc.revision,
        PDF_V2.to_vec(),
        Some("Segunda versão"),
    ))
    .await?;
    assert_eq!(v2.version_number, 2);

    app.command("sealed:rotate-keys").await.assert_successful();
    let after_rotate = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(vault::title(&after_rotate)?, "Documento Rotação");
    assert_eq!(vault::contents(&after_rotate).await?, PDF_V2);
    let v1 = VaultDocumentVersion::query()
        .filter(
            VaultDocumentVersion::firm_id.eq(f.firm.id)
                & VaultDocumentVersion::document_id.eq(doc.id)
                & VaultDocumentVersion::version_number.eq(1),
        )
        .first_or_fail()
        .await?;
    assert_eq!(vault::read_version_bytes(&v1).await?, PDF_V1);

    Ok(())
}
