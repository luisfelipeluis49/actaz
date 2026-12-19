use super::{Fixture, PDF_V1, PDF_V2, fixture, store_pdf_v1};
use app::config::filesystems::VAULT_DISK;
use app::models::{VaultDocument, VaultDocumentVersion};
use app::services::ged::{self, TransitionInput};
use app::services::sod::{self, SodRule};
use app::services::vault;
use laravel::http::client::Attachment;
use laravel::testing::prelude::*;
use laravel::{db, storage};
use serde_json::json;
use sha2::Digest;

async fn draft_review_transitions(app: &Application, f: &Fixture, doc: &VaultDocument) {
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
}

async fn sod_blocks_author_then_second_admin_approves(app: &Application, f: &Fixture, doc: &VaultDocument) {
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
}

async fn signing_then_archive_transitions(app: &Application, f: &Fixture, doc: &VaultDocument) {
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
}

async fn append_only_log_and_descartado_terminal(
    app: &Application,
    f: &Fixture,
    doc: &VaultDocument,
) -> laravel::Result<()> {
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
    Ok(())
}

async fn relaxed_sod_author_approves(f: &Fixture) -> laravel::Result<VaultDocument> {
    // SoD override allows author to approve when relaxed
    sod::relax_rule(
        f.firm.id,
        f.admin.id,
        SodRule::DocumentApprove,
        "Escritório em plantão com único aprovador disponível",
    )
    .await?;
    let doc2 = store_pdf_v1(f, "Rascunho com Override", "petition").await?;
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
    Ok(approved)
}

#[laravel::test]
async fn lifecycle_transitions_review_gate_outside_signing_and_terminal_rejection(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = store_pdf_v1(&f, "Minuta de Contrato", "contract").await?;
    assert_eq!(doc.lifecycle_state, "arquivado");
    assert_eq!(doc.current_version_number, 1);

    db::query!(
        "UPDATE vault_documents SET lifecycle_state = 'solicitado', requires_review = TRUE
         WHERE firm_id = {f.firm.id} AND id = {doc.id}"
    )
    .update()
    .await?;

    draft_review_transitions(&app, &f, &doc).await;
    sod_blocks_author_then_second_admin_approves(&app, &f, &doc).await;
    signing_then_archive_transitions(&app, &f, &doc).await;
    append_only_log_and_descartado_terminal(&app, &f, &doc).await?;

    let approved = relaxed_sod_author_approves(&f).await?;
    assert_eq!(approved.lifecycle_state, "aprovado");

    Ok(())
}

#[laravel::test]
async fn requires_review_cannot_start_in_arquivado(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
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

async fn upload_second_version(app: &Application, f: &Fixture, doc: &VaultDocument) {
    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .form([
            ("expected_revision", doc.revision.to_string().as_str()),
            ("change_note", "Revisão de fatos"),
        ])
        .attach("file", Attachment::from_data(PDF_V2.to_vec(), "v2.pdf"))
        .await
        .assert_status(302);
}

async fn v1_remains_downloadable(app: &Application, f: &Fixture, doc: &VaultDocument, version: &VaultDocumentVersion) {
    let dl_v1 = app
        .get(format!("/erp/juridico/documentos/{}/versoes/{}", doc.id, version.id))
        .acting_as(&f.admin)
        .await;
    dl_v1.assert_status(200);
    assert_eq!(dl_v1.text().as_bytes(), PDF_V1);
}

async fn restore_v1_as_v3(
    app: &Application,
    f: &Fixture,
    doc: &VaultDocument,
    version: &VaultDocumentVersion,
) -> laravel::Result<VaultDocument> {
    // Restoring v1 creates a new version v3
    let updated_doc = VaultDocument::find_or_fail(doc.id).await?;
    app.post(format!(
        "/erp/juridico/documentos/{}/versoes/{}/restaurar",
        doc.id, version.id
    ))
    .acting_as(&f.admin)
    .json(json!({ "expected_revision": updated_doc.revision }))
    .await
    .assert_status(302);

    let after_restore = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(after_restore.current_version_number, 3);
    assert_eq!(after_restore.sha256, hex::encode(sha2::Sha256::digest(PDF_V1)));
    Ok(after_restore)
}

async fn verify_integrity_and_tamper(app: &Application, f: &Fixture, doc: &VaultDocument) -> laravel::Result<()> {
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
async fn versioning_restore_integrity_check_and_tamper_detection(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = store_pdf_v1(&f, "Petição Versionada", "petition").await?;

    upload_second_version(&app, &f, &doc).await;

    let versions = VaultDocumentVersion::query()
        .filter(VaultDocumentVersion::firm_id.eq(f.firm.id) & VaultDocumentVersion::document_id.eq(doc.id))
        .order_by(VaultDocumentVersion::version_number.asc())
        .get()
        .await?;
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].sha256, hex::encode(sha2::Sha256::digest(PDF_V1)));
    assert_eq!(versions[1].sha256, hex::encode(sha2::Sha256::digest(PDF_V2)));

    // Old version v1 is still downloadable and decrypts to PDF_V1
    v1_remains_downloadable(&app, &f, &doc, &versions[0]).await;

    let after_restore = restore_v1_as_v3(&app, &f, &doc, &versions[0]).await?;

    // Finding 1: title remains decryptable after v2 upload, v1 restore, and listing
    assert_eq!(vault::title(&after_restore)?, "Petição Versionada");
    app.get("/erp/juridico/documentos")
        .acting_as(&f.admin)
        .await
        .assert_status(200);

    verify_integrity_and_tamper(&app, &f, &doc).await?;
    Ok(())
}
