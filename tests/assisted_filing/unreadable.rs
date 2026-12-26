//! A package for a court whose sealed data, label or number no key opens (#519): it is shown, and never sent.

use app::services::court_filing::{CreatePackageInput, create_package, run_preflight};
use laravel::testing::prelude::*;

use super::{
    VALID_TJSP_CNJ, create_simple_package, minimal_pdf, multipart_receipt_body, prepare_ready_package, setup_fixture,
};
use crate::common::encrypted::{assert_opens, lose, stored};

const LIST: &str = "/erp/juridico/peticionamento";

#[laravel::test]
async fn the_list_keeps_a_lost_package_and_no_court_gets_it(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(VALID_TJSP_CNJ, true).await?;
    let healthy = create_simple_package(&fx.legal_case, &fx.admin, "Pacote legível", "manifestacao", false).await?;
    let input = CreatePackageInput {
        title: "Pacote perdido".to_owned(),
        cnj_number: None,
        petition_kind: "manifestacao".to_owned(),
        deadline_id: None,
        classe_processual: None,
        assunto_processual: None,
        notes: None,
        double_check_required: false,
    };
    let damaged = create_package(&fx.legal_case, &fx.admin, input).await?;
    lose("filing_packages", "sealed_metadata_encrypted", damaged.id).await?;

    assert_opens(&app, &fx.admin, LIST, "Pacote legível").await;
    let of_case = format!("/erp/juridico/cases/{}", fx.legal_case.id);
    app.get(of_case).acting_as(&fx.admin).await.assert_ok();
    app.get(format!("{LIST}/{}", damaged.id))
        .acting_as(&fx.admin)
        .await
        .assert_ok();
    let damaged = app::models::FilingPackage::find_or_fail(damaged.id).await?;
    let refused = run_preflight(&damaged, &fx.admin).await;
    assert_eq!(refused.err().map(|error| error.status().as_u16()), Some(422));
    assert_eq!(healthy.resolved_metadata()?.title, "Pacote legível");
    Ok(())
}

/// A court gave a number, and nobody can read it: a second filing must not look like the first one.
#[laravel::test]
async fn a_receipt_waits_while_the_number_of_the_court_is_lost(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(VALID_TJSP_CNJ, false).await?;
    let ready = prepare_ready_package(&fx, "Pacote protocolado", "manifestacao", false).await?;
    let confirmed = app::services::court_filing::confirm_package(&ready, &fx.admin, ready.revision, true, None).await?;
    let kept = lose("filing_packages", "protocol_number_encrypted", confirmed.id).await?;

    assert_opens(
        &app,
        &fx.admin,
        &format!("{LIST}/{}", confirmed.id),
        "Pacote protocolado",
    )
    .await;
    let body = multipart_receipt_body("limite", confirmed.revision, "2026.0001", None, &minimal_pdf());
    let refused = app
        .post(format!("{LIST}/{}/protocolar", confirmed.id))
        .acting_as(&fx.admin)
        .header("accept", "application/json")
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "multipart/form-data; boundary=limite")
        .body(body)
        .await;
    refused.assert_status(422);
    assert!(refused.text().contains("ilegível"), "{}", refused.text());
    let after = stored("filing_packages", "protocol_number_encrypted", confirmed.id).await?;
    assert_eq!(after, Some(kept));
    Ok(())
}
