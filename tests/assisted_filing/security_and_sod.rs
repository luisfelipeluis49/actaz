use app::models::{
    ActivityLog, FilingAttempt, FilingPackage, FilingPackageAttachment, Firm, LEVEL_SIGILOSO, LegalCase,
};
use app::services::court_filing::{
    AttachDocumentInput, CreatePackageInput, FakeCourtFiler, ManualReceiptInput, attach_document, confirm_package,
    create_package, rotate_encrypted_fields, submit_filing,
};
use laravel::crypt;
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, civil};
use serde_json::json;

use crate::common::members::member_with_permissions;

use super::{
    VALID_TJSP_CNJ, minimal_pdf, multipart_receipt_body, prepare_ready_package, setup_fixture, store_vault_file,
};

#[laravel::test]
async fn two_person_double_check_enforces_sod_without_admin_bypass(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(VALID_TJSP_CNJ, false).await?;
    let ready = prepare_ready_package(&fx, "Petição com dupla checagem", "contestacao", true).await?;
    let confirmed = confirm_package(&ready, &fx.admin, ready.revision, true, Some(true)).await?;

    // Confirmer (even Administrator) trying to double-check own confirmation -> 403!
    app.post(format!("/erp/juridico/peticionamento/{}/conferencia", confirmed.id))
        .acting_as(&fx.admin)
        .json(json!({ "revision": confirmed.revision }))
        .await
        .assert_status(403);

    let reviewer = member_with_permissions(&fx.firm, &["law.cases.view", "law.deadlines.double_check"]).await?;
    app.post(format!("/erp/juridico/peticionamento/{}/conferencia", confirmed.id))
        .acting_as(&reviewer)
        .json(json!({ "revision": confirmed.revision }))
        .await
        .assert_redirect();

    let checked = FilingPackage::find_or_fail(confirmed.id).await?;
    assert_eq!(checked.double_checked_by_user_id, Some(reviewer.id));

    let boundary = "actaz-boundary-sod";
    let body = multipart_receipt_body(boundary, checked.revision, "PROT-SOD-001", None, &minimal_pdf());
    app.post(format!("/erp/juridico/peticionamento/{}/protocolar", confirmed.id))
        .acting_as(&fx.admin)
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(body)
        .await
        .assert_redirect();
    assert_eq!(FilingPackage::find_or_fail(confirmed.id).await?.status, "filed");
    Ok(())
}

#[laravel::test]
async fn sealed_case_encrypts_package_metadata_blocks_outsiders_and_rotates_keys(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(VALID_TJSP_CNJ, true).await?;
    let pdf = store_vault_file(
        fx.firm.id,
        fx.legal_case.id,
        fx.admin.id,
        "Petição sigilosa",
        minimal_pdf(),
    )
    .await?;
    let pkg = create_sealed_package(&fx).await?;
    let (_pkg, att) = attach_document(
        &pkg,
        &fx.legal_case,
        &fx.admin,
        AttachDocumentInput {
            vault_document_id: pdf.id,
            role: "petition".to_string(),
            label: Some("Laudo médico sigiloso".to_string()),
        },
    )
    .await?;
    assert_sealed_columns_hidden(&pkg, &att)?;
    assert_uniform_404_for_outsiders(&app, &fx.firm, pkg.id).await?;
    let raw_meta: String = db::query!("SELECT sealed_metadata_encrypted FROM filing_packages WHERE id = {pkg.id}")
        .scalar::<String>()
        .await?
        .expect("encrypted meta");
    assert!(crypt::decrypt_string(&raw_meta)?.contains(VALID_TJSP_CNJ));
    let _rotated = rotate_encrypted_fields().await?;
    Ok(())
}

fn assert_sealed_columns_hidden(
    pkg: &FilingPackage,
    att: &app::models::FilingPackageAttachment,
) -> laravel::Result<()> {
    assert_eq!(pkg.title, "Pacote sigiloso");
    assert_eq!(pkg.cnj_number, "");
    assert!(pkg.classe_processual.is_none());
    assert_eq!(pkg.resolved_metadata()?.title, "Título confidencial do menor");
    assert_eq!(pkg.resolved_metadata()?.cnj_number, VALID_TJSP_CNJ);
    assert_eq!(att.label, "Anexo sigiloso");
    assert_eq!(att.resolved_label()?, "Laudo médico sigiloso");
    Ok(())
}

async fn create_sealed_package(fx: &super::FilingFixture) -> laravel::Result<FilingPackage> {
    create_package(
        &fx.legal_case,
        &fx.admin,
        CreatePackageInput {
            title: "Título confidencial do menor".to_string(),
            cnj_number: None,
            petition_kind: "manifestacao".to_string(),
            deadline_id: None,
            classe_processual: Some("Alimentos".to_string()),
            assunto_processual: Some("Guarda".to_string()),
            notes: Some("Nota sigilosa".to_string()),
            double_check_required: false,
        },
    )
    .await
}

async fn assert_uniform_404_for_outsiders(app: &Application, firm: &Firm, pkg_id: i64) -> laravel::Result<()> {
    let outsider = member_with_permissions(firm, &["law.cases.view", "law.cases.manage"]).await?;
    app.get(format!("/erp/juridico/peticionamento/{pkg_id}"))
        .acting_as(&outsider)
        .await
        .assert_status(404);

    let other_firm = create!(Firm::factory() {}).await?;
    let other_user = member_with_permissions(&other_firm, &["law.cases.view", "law.cases.manage"]).await?;
    app.get(format!("/erp/juridico/peticionamento/{pkg_id}"))
        .acting_as(&other_user)
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test]
async fn confirm_cannot_downgrade_double_check_requirement(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(VALID_TJSP_CNJ, false).await?;
    let ready = prepare_ready_package(&fx, "Petição com SoD obrigatório", "contestacao", true).await?;
    let confirmed = confirm_package(&ready, &fx.admin, ready.revision, true, Some(false)).await?;
    assert!(confirmed.double_check_required);

    let log = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(fx.firm.id)
                & ActivityLog::subject_type.eq("filing_package")
                & ActivityLog::subject_id.eq(confirmed.id)
                & ActivityLog::action.eq("filing_package.confirmed"),
        )
        .first_or_fail()
        .await?;
    assert_eq!(log.metadata["double_check_required"], json!(true));
    Ok(())
}

#[laravel::test]
async fn sealing_existing_unsealed_case_reseals_package_and_attachments(_app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture(VALID_TJSP_CNJ, false).await?;
    let pdf = store_vault_file(fx.firm.id, fx.legal_case.id, fx.admin.id, "Petição", minimal_pdf()).await?;
    let pkg = create_sealed_package(&fx).await?;
    let (_pkg, att) = attach_document(
        &pkg,
        &fx.legal_case,
        &fx.admin,
        AttachDocumentInput {
            vault_document_id: pdf.id,
            role: "petition".to_string(),
            label: Some("Laudo médico sigiloso".to_string()),
        },
    )
    .await?;
    assert_eq!(pkg.title, "Título confidencial do menor");
    assert_eq!(att.label, "Laudo médico sigiloso");

    fx.legal_case.seal(fx.admin.id).await?;
    let resealed_pkg = FilingPackage::find_or_fail(pkg.id).await?;
    let resealed_att = FilingPackageAttachment::find_or_fail(att.id).await?;
    assert_sealed_columns_hidden(&resealed_pkg, &resealed_att)?;
    assert!(resealed_pkg.assunto_processual.is_none());
    assert!(resealed_pkg.notes.is_none());

    fx.legal_case.unseal().await?;
    assert_unsealed_package_restored(pkg.id, att.id).await
}

async fn assert_unsealed_package_restored(pkg_id: i64, att_id: i64) -> laravel::Result<()> {
    let unsealed_pkg = FilingPackage::find_or_fail(pkg_id).await?;
    let unsealed_att = FilingPackageAttachment::find_or_fail(att_id).await?;
    assert_eq!(unsealed_pkg.title, "Título confidencial do menor");
    assert_eq!(unsealed_pkg.cnj_number, VALID_TJSP_CNJ);
    assert!(unsealed_pkg.sealed_metadata_encrypted.is_none());
    assert_eq!(unsealed_att.label, "Laudo médico sigiloso");
    assert!(unsealed_att.sealed_label_encrypted.is_none());
    Ok(())
}

#[laravel::test]
async fn sigiloso_attachment_on_unsealed_case_is_encrypted_and_hidden_from_viewers(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(VALID_TJSP_CNJ, false).await?;
    let (pkg, att) = attach_sigiloso_evidence(&fx, "Prontuário restrito").await?;
    assert_eq!(att.label, "Anexo sigiloso");
    assert!(att.sealed_label_encrypted.is_some());

    let viewer = member_with_permissions(&fx.firm, &["law.cases.view"]).await?;
    let body = app
        .get(format!("/erp/juridico/peticionamento/{}", pkg.id))
        .acting_as(&viewer)
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(&app).await)
        .await
        .assert_ok()
        .text();
    assert!(!body.contains("Prontuário restrito"));
    assert!(body.contains("Anexo sigiloso"));
    Ok(())
}

async fn attach_sigiloso_evidence(
    fx: &super::FilingFixture,
    label: &str,
) -> laravel::Result<(FilingPackage, FilingPackageAttachment)> {
    let secret_doc = store_vault_file(
        fx.firm.id,
        fx.legal_case.id,
        fx.admin.id,
        "Prova sigilosa",
        minimal_pdf(),
    )
    .await?;
    db::query!(
        "UPDATE vault_documents SET confidentiality_level = {LEVEL_SIGILOSO}
         WHERE firm_id = {fx.firm.id} AND id = {secret_doc.id}"
    )
    .update()
    .await?;
    let pkg = create_sealed_package(fx).await?;
    attach_document(
        &pkg,
        &fx.legal_case,
        &fx.admin,
        AttachDocumentInput {
            vault_document_id: secret_doc.id,
            role: "evidence".to_string(),
            label: Some(label.to_string()),
        },
    )
    .await
}

#[laravel::test]
async fn retention_purge_deletes_filing_packages_and_cascades(_app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture(VALID_TJSP_CNJ, false).await?;
    let ready = prepare_ready_package(&fx, "Pacote arquivado", "manifestacao", false).await?;
    let confirmed = confirm_package(&ready, &fx.admin, ready.revision, true, None).await?;
    let filer = FakeCourtFiler::handoff_required("captcha");
    submit_filing(&confirmed, &fx.legal_case, &fx.admin, confirmed.revision, None, &filer).await?;

    let closed_on = civil::date(2020, 1, 10);
    update!(fx.legal_case {
        status: "archived".to_string(),
        closed_on: Some(closed_on),
    })
    .await?;
    let archived = LegalCase::find_or_fail(fx.legal_case.id).await?;
    Box::pin(app::services::retention::purge_case(
        civil::date(2026, 12, 20),
        &archived,
    ))
    .await?;

    assert!(FilingPackage::find(confirmed.id).await?.is_none());
    let att_count = FilingPackageAttachment::query()
        .filter(FilingPackageAttachment::filing_package_id.eq(confirmed.id))
        .count()
        .await?;
    let attempt_count = FilingAttempt::query()
        .filter(FilingAttempt::filing_package_id.eq(confirmed.id))
        .count()
        .await?;
    assert_eq!(att_count, 0);
    assert_eq!(attempt_count, 0);
    Ok(())
}

#[laravel::test]
async fn future_filed_at_is_rejected_before_filer_submit(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(VALID_TJSP_CNJ, false).await?;
    let ready = prepare_ready_package(&fx, "Pacote futuro", "manifestacao", false).await?;
    let confirmed = confirm_package(&ready, &fx.admin, ready.revision, true, None).await?;
    let filer = FakeCourtFiler::succeed_with("PROT-FUTURE", minimal_pdf(), "application/pdf");
    let receipt = ManualReceiptInput {
        protocol_number: "PROT-FUTURE".to_string(),
        filed_at: laravel::now().timestamp() + 10.minutes(),
        receipt_bytes: minimal_pdf(),
    };
    let res = submit_filing(
        &confirmed,
        &fx.legal_case,
        &fx.admin,
        confirmed.revision,
        Some(receipt),
        &filer,
    )
    .await;
    assert!(res.is_err());
    assert!(filer.recorded_requests().is_empty());
    let after = FilingPackage::find_or_fail(confirmed.id).await?;
    assert_eq!(after.status, "confirmed");
    assert_eq!(after.revision, confirmed.revision);
    Ok(())
}
