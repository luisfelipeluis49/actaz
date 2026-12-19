use super::{Fixture, PDF_V1, fixture, store_pdf_v1};
use app::config::filesystems::VAULT_DISK;
use app::models::{Contact, LegalCase, VaultDisposalTerm, VaultDocument, VaultDocumentLifecycleLog};
use app::services::ged;
use app::services::lgpd_requests::export::build_contact_export_package;
use app::services::vault::{self, NewDocument};
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::{db, storage};
use serde_json::json;

async fn digitized_upload_flow(app: &Application, f: &Fixture, contact: &Contact) {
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
}

async fn hide_contact_document_as_sigiloso(f: &Fixture, contact: &Contact) -> laravel::Result<()> {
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
    Ok(())
}

#[laravel::test]
async fn digitization_metadata_and_lgpd_export_respect_sigiloso(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm.id,
        name: "Titular Digitalizado",
    })
    .await?;

    digitized_upload_flow(&app, &f, &contact).await;
    hide_contact_document_as_sigiloso(&f, &contact).await?;

    let pkg = build_contact_export_package(f.firm.id, contact.id).await?;
    assert_eq!(pkg.vault_documents.len(), 1);
    assert_eq!(pkg.vault_documents[0].document_origin, "digitalizado");
    assert_eq!(
        pkg.vault_documents[0].digitization_document_type.as_deref(),
        Some("Contrato de Honorários")
    );

    Ok(())
}

async fn retention_floor_and_extension(app: &Application, f: &Fixture) {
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
}

async fn store_case_linked_doc(f: &Fixture, legal_case: &LegalCase) -> laravel::Result<VaultDocument> {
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
    Ok(case_doc)
}

async fn close_case_recomputing_retention(f: &Fixture, legal_case: &LegalCase) -> laravel::Result<()> {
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
    Ok(())
}

async fn legal_hold_blocks_disposal(
    app: &Application,
    f: &Fixture,
    case_doc: &VaultDocument,
    refreshed: &VaultDocument,
) {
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
}

async fn release_hold_and_request_disposal(
    app: &Application,
    f: &Fixture,
    case_doc: &VaultDocument,
) -> laravel::Result<i64> {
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
    Ok(req_id)
}

async fn approve_disposal(app: &Application, f: &Fixture, req_id: i64) {
    // Requester cannot approve own request (two-person SoD)
    app.post(format!("/adm/eliminacao-documentos/{req_id}/aprovar"))
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .json(json!({ "expected_revision": 1 }))
        .await
        .assert_status(422);

    // Second admin approves disposal
    app.post(format!("/adm/eliminacao-documentos/{req_id}/aprovar"))
        .acting_as(&f.second_admin)
        .json(json!({ "expected_revision": 1, "decision_note": "Conferido e aprovado" }))
        .await
        .assert_status(302);
}

async fn verify_disposal_persisted(
    f: &Fixture,
    case_doc: &VaultDocument,
    req_id: i64,
    old_path: String,
) -> laravel::Result<()> {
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
async fn retention_policy_floor_case_close_legal_hold_and_two_person_disposal(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    retention_floor_and_extension(&app, &f).await;

    // Case-linked document gets retention_ends_on when case closes
    let legal_case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        status: "active",
    })
    .await?;
    let case_doc = store_case_linked_doc(&f, &legal_case).await?;
    close_case_recomputing_retention(&f, &legal_case).await?;

    let refreshed = VaultDocument::find_or_fail(case_doc.id).await?;
    assert_eq!(refreshed.retention_ends_on, Some("2025-01-10".parse().unwrap()));

    legal_hold_blocks_disposal(&app, &f, &case_doc, &refreshed).await;
    let req_id = release_hold_and_request_disposal(&app, &f, &case_doc).await?;

    let old_path = refreshed.storage_path.clone();
    approve_disposal(&app, &f, req_id).await;
    verify_disposal_persisted(&f, &case_doc, req_id, old_path).await?;

    Ok(())
}

#[laravel::test]
async fn disposed_documents_ignore_digitization_and_integrity_updates(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = store_pdf_v1(&f, "Doc Descartado", "other").await?;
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
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = store_pdf_v1(&f, "Doc Restrito", "other").await?;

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
