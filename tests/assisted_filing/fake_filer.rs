use app::models::{FilingAttempt, FilingPackage, VaultDocument};
use app::services::court_filing::{
    FakeCourtFiler, SubmitOutcome, confirm_package, record_handoff_court_check, submit_filing,
};
use laravel::testing::prelude::*;

use super::{VALID_TJSP_CNJ, minimal_pdf, prepare_ready_package, setup_fixture};

#[laravel::test]
async fn fake_court_filer_supports_handoff_and_submitted_outcomes(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(VALID_TJSP_CNJ, false).await?;
    let ready = prepare_ready_package(&fx, "Petição via FakeCourtFiler", "manifestacao", false).await?;
    let confirmed = confirm_package(&ready, &fx.admin, ready.revision, true, None).await?;
    let handed = run_handoff_step(&fx, &confirmed).await?;

    let reconfirmed = confirm_package(&handed, &fx.admin, handed.revision, true, None).await?;
    let cleared = record_handoff_court_check(&reconfirmed, &fx.admin, reconfirmed.revision, true).await?;
    let ok_filer = FakeCourtFiler::succeed_with("PROT-FAKE-999", minimal_pdf(), "application/pdf");
    let outcome = submit_filing(&cleared, &fx.legal_case, &fx.admin, cleared.revision, None, &ok_filer).await?;
    let SubmitOutcome::Filed {
        package: filed,
        attempt: filed_attempt,
        filing_proof_id,
        receipt_vault_document_id,
        ..
    } = outcome
    else {
        panic!("expected Filed");
    };
    assert_eq!(filed.status, "filed");
    assert_eq!(filed.protocol_number_text().as_deref(), Some("PROT-FAKE-999"));
    assert_eq!(filed_attempt.status, "submitted");
    assert!(filing_proof_id.is_none());
    assert_fake_filer_receipt_and_attempts(&ok_filer, &reconfirmed, receipt_vault_document_id).await
}

async fn run_handoff_step(fx: &super::FilingFixture, confirmed: &FilingPackage) -> laravel::Result<FilingPackage> {
    let handoff_filer = FakeCourtFiler::handoff_required("captcha_detected");
    let outcome = submit_filing(
        confirmed,
        &fx.legal_case,
        &fx.admin,
        confirmed.revision,
        None,
        &handoff_filer,
    )
    .await?;
    let SubmitOutcome::HandoffRequired {
        package: handed,
        attempt,
        error_code,
        ..
    } = outcome
    else {
        panic!("expected HandoffRequired");
    };
    assert_eq!(handed.status, "handoff_required");
    assert_eq!(attempt.status, "handoff_required");
    assert_eq!(error_code, "captcha_detected");
    assert_eq!(handoff_filer.recorded_requests().len(), 1);
    Ok(handed)
}

async fn assert_fake_filer_receipt_and_attempts(
    ok_filer: &FakeCourtFiler,
    reconfirmed: &FilingPackage,
    receipt_vault_document_id: Option<i64>,
) -> laravel::Result<()> {
    let doc = VaultDocument::find_or_fail(receipt_vault_document_id.expect("vault receipt")).await?;
    assert_eq!(doc.kind, "receipt");
    assert!(doc.retention_obligation);
    let recorded = ok_filer.recorded_requests();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].cnj_digits, "10001233520248260100");
    assert_eq!(
        recorded[0].confirmation_sha256,
        reconfirmed.confirmation_sha256.clone().unwrap()
    );
    let attempts = FilingAttempt::query()
        .filter(FilingAttempt::filing_package_id.eq(reconfirmed.id))
        .get()
        .await?;
    assert_eq!(attempts.len(), 2);
    Ok(())
}
