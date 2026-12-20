use app::models::{FilingPackage, Firm};
use app::services::court_filing::{
    AttachDocumentInput, CreatePackageInput, attach_document, confirm_package, create_package, rotate_encrypted_fields,
};
use laravel::crypt;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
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
    assert_eq!(att.resolved_label(), "Laudo médico sigiloso");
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
