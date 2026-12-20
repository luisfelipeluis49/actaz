use app::models::deadline_workflow::WorkflowStatus;
use app::models::{ActivityLog, Deadline, FilingPackage, FilingProof, VaultDocument};
use app::services::court_filing::{AttachDocumentInput, attach_document, run_preflight};
use laravel::testing::prelude::*;
use serde_json::json;

use super::{
    VALID_TJSP_CNJ, VALID_TRT2_CNJ, create_in_progress_deadline, create_simple_package, minimal_pdf, minimal_png,
    multipart_receipt_body, prepare_ready_package, setup_fixture, store_vault_file,
};

#[laravel::test]
async fn preflight_rejects_invalid_cnj_missing_petition_and_non_pdf(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture("1000123-00.2024.8.26.0100", false).await?;
    let pkg = create_simple_package(&fx.legal_case, &fx.admin, "CNJ inválido", "manifestacao", false).await?;
    let checked = run_preflight(&pkg, &fx.admin).await?;
    assert!(!checked.preflight_passed);
    assert_eq!(checked.status, "draft");

    let fx_pje = setup_fixture(VALID_TRT2_CNJ, false).await?;
    let png = store_vault_file(
        fx_pje.firm.id,
        fx_pje.legal_case.id,
        fx_pje.admin.id,
        "PNG como petição",
        minimal_png(),
    )
    .await?;
    let pkg2 = create_simple_package(&fx_pje.legal_case, &fx_pje.admin, "Petição PNG", "manifestacao", false).await?;
    attach_document(
        &pkg2,
        &fx_pje.legal_case,
        &fx_pje.admin,
        AttachDocumentInput {
            vault_document_id: png.id,
            role: "petition".to_string(),
            label: None,
        },
    )
    .await?;
    assert!(!run_preflight(&pkg2, &fx_pje.admin).await?.preflight_passed);
    Ok(())
}

#[laravel::test]
async fn full_http_lifecycle_with_deadline_stores_receipt_and_audit_trail(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(VALID_TJSP_CNJ, false).await?;
    let deadline = create_in_progress_deadline(fx.firm.id, fx.legal_case.id, fx.admin.id).await?;
    let pdf = store_vault_file(fx.firm.id, fx.legal_case.id, fx.admin.id, "Contestação", minimal_pdf()).await?;
    let pkg = http_create_attach_and_confirm(&app, &fx.admin, fx.legal_case.id, deadline.id, pdf.id).await?;

    let boundary = "actaz-boundary-212";
    let body = multipart_receipt_body(boundary, pkg.revision, "PROT-TJSP-2026-001", None, &minimal_pdf());
    app.post(format!("/erp/juridico/peticionamento/{}/protocolar", pkg.id))
        .acting_as(&fx.admin)
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(body)
        .await
        .assert_redirect();

    assert_filed_receipt_and_audit(&fx.firm.id, pkg.id, deadline.id).await?;
    assert_pages_render(&app, &fx.admin, fx.legal_case.id, pkg.id).await;
    Ok(())
}

async fn http_create_attach_and_confirm(
    app: &Application,
    actor: &app::models::User,
    case_id: i64,
    deadline_id: i64,
    pdf_id: i64,
) -> laravel::Result<FilingPackage> {
    app.post(format!("/erp/juridico/cases/{case_id}/peticionamento"))
        .acting_as(actor)
        .json(json!({ "title": "Contestação", "petition_kind": "contestacao", "deadline_id": deadline_id }))
        .await
        .assert_redirect();
    let pkg = FilingPackage::query()
        .filter(FilingPackage::legal_case_id.eq(case_id))
        .first_or_fail()
        .await?;
    app.post(format!("/erp/juridico/peticionamento/{}/anexos", pkg.id))
        .acting_as(actor)
        .json(json!({ "vault_document_id": pdf_id, "role": "petition" }))
        .await
        .assert_redirect();
    app.post(format!("/erp/juridico/peticionamento/{}/pre-check", pkg.id))
        .acting_as(actor)
        .await
        .assert_redirect();
    let ready = FilingPackage::find_or_fail(pkg.id).await?;
    assert_eq!(ready.status, "ready_for_confirmation");
    app.post(format!("/erp/juridico/peticionamento/{}/confirmar", pkg.id))
        .acting_as(actor)
        .json(json!({ "revision": ready.revision, "acknowledge_content": true }))
        .await
        .assert_redirect();
    FilingPackage::find_or_fail(pkg.id).await
}

async fn assert_filed_receipt_and_audit(firm_id: &i64, pkg_id: i64, deadline_id: i64) -> laravel::Result<()> {
    let filed = FilingPackage::find_or_fail(pkg_id).await?;
    assert_eq!(filed.status, "filed");
    assert_eq!(filed.protocol_number_text().as_deref(), Some("PROT-TJSP-2026-001"));
    let proof = FilingProof::find_or_fail(filed.filing_proof_id.expect("proof id")).await?;
    assert_eq!(proof.protocol_number_text()?, "PROT-TJSP-2026-001");
    let receipt_doc = VaultDocument::find_or_fail(filed.receipt_vault_document_id.expect("vault doc")).await?;
    assert_eq!(receipt_doc.kind, "receipt");
    assert!(receipt_doc.retention_obligation);
    assert_eq!(
        Deadline::find_or_fail(deadline_id).await?.workflow(),
        WorkflowStatus::Filed
    );

    let actions: Vec<String> = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(*firm_id)
                & ActivityLog::subject_type.eq("filing_package")
                & ActivityLog::subject_id.eq(pkg_id),
        )
        .get()
        .await?
        .into_iter()
        .map(|l| l.action)
        .collect();
    for expected in [
        "filing_package.created",
        "filing_package.preflight_checked",
        "filing_package.confirmed",
        "filing_package.filed",
    ] {
        assert!(actions.iter().any(|a| a == expected), "missing {expected}");
    }
    Ok(())
}

async fn assert_pages_render(app: &Application, actor: &app::models::User, case_id: i64, pkg_id: i64) {
    app.get(format!("/erp/juridico/cases/{case_id}"))
        .acting_as(actor)
        .await
        .assert_ok();
    app.get("/erp/juridico/peticionamento")
        .acting_as(actor)
        .await
        .assert_ok();
    app.get(format!("/erp/juridico/peticionamento/{pkg_id}"))
        .acting_as(actor)
        .await
        .assert_ok();
}

#[laravel::test]
async fn unconfirmed_or_modified_package_is_blocked_and_stale_revision_is_409(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(VALID_TJSP_CNJ, false).await?;
    let ready = prepare_ready_package(&fx, "Recurso", "recurso", false).await?;
    let pdf2 = store_vault_file(fx.firm.id, fx.legal_case.id, fx.admin.id, "Anexo 2", minimal_pdf()).await?;

    let boundary = "actaz-boundary-unconfirmed";
    let body = multipart_receipt_body(boundary, ready.revision, "PROT-000", None, &minimal_pdf());
    app.post(format!("/erp/juridico/peticionamento/{}/protocolar", ready.id))
        .acting_as(&fx.admin)
        .header("accept", "application/json")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(body)
        .await
        .assert_status(422);

    app.post(format!("/erp/juridico/peticionamento/{}/confirmar", ready.id))
        .acting_as(&fx.admin)
        .json(json!({ "revision": ready.revision - 1, "acknowledge_content": true }))
        .await
        .assert_status(409);

    assert_modify_invalidates_and_cancel_is_terminal(&app, &fx, ready, pdf2.id).await
}

async fn assert_modify_invalidates_and_cancel_is_terminal(
    app: &Application,
    fx: &super::FilingFixture,
    ready: FilingPackage,
    extra_doc_id: i64,
) -> laravel::Result<()> {
    app.post(format!("/erp/juridico/peticionamento/{}/confirmar", ready.id))
        .acting_as(&fx.admin)
        .json(json!({ "revision": ready.revision, "acknowledge_content": true }))
        .await
        .assert_redirect();
    let confirmed = FilingPackage::find_or_fail(ready.id).await?;
    attach_document(
        &confirmed,
        &fx.legal_case,
        &fx.admin,
        AttachDocumentInput {
            vault_document_id: extra_doc_id,
            role: "evidence".to_string(),
            label: None,
        },
    )
    .await?;
    let invalidated = FilingPackage::find_or_fail(ready.id).await?;
    assert_eq!(invalidated.status, "draft");
    assert!(invalidated.confirmation_sha256.is_none());
    assert_cancel_is_terminal(app, &fx.admin, &invalidated).await
}

async fn assert_cancel_is_terminal(
    app: &Application,
    actor: &app::models::User,
    pkg: &FilingPackage,
) -> laravel::Result<()> {
    app.post(format!("/erp/juridico/peticionamento/{}/cancelar", pkg.id))
        .acting_as(actor)
        .json(json!({ "revision": pkg.revision }))
        .await
        .assert_redirect();
    let cancelled = FilingPackage::find_or_fail(pkg.id).await?;
    app.post(format!("/erp/juridico/peticionamento/{}/cancelar", pkg.id))
        .acting_as(actor)
        .json(json!({ "revision": cancelled.revision }))
        .await
        .assert_status(422);
    Ok(())
}
