use std::sync::Arc;

use app::jobs::SweepStalledFilingSubmissions;
use app::models::{FilingAttempt, FilingPackage};
use app::services::court_filing::{
    BoxFuture, CourtFiler, CourtFilerError, CourtFilingRateLimiter, DisabledCloudA3Signer, FakeClock,
    FakeMniCertificateProvider, FakeMniTransport, FilingRequest, FilingSubmissionResult, LiveMniTransport,
    ManualCourtFiler, ManualReceiptInput, MniClientAuth, MniResponse, MniTransport, MniTransportError, PJE_MNI_CHANNEL,
    PjeMniCourtFiler, SubmitOutcome, confirm_package, credentials, map_transport_error, mni_endpoint_for_court,
    submit_filing, verified_mni_endpoint_for_court,
};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::json;

use super::{enroll_test_a1, fixture_with_new_case, minimal_pdf, prepare_confirmed_package, setup_fixture};

const MOCK_MNI_URL: &str = "https://mock-pje.example.test/pje/intercomunicacao";

struct StubResultFiler {
    result: FilingSubmissionResult,
}

impl CourtFiler for StubResultFiler {
    fn channel(&self) -> &'static str {
        PJE_MNI_CHANNEL
    }

    fn submit<'a>(
        &'a self,
        _request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        let res = self.result.clone();
        Box::pin(async move { Ok(res) })
    }
}

#[laravel::test]
async fn stale_submitting_job_recovers_stuck_packages_to_handoff_and_keeps_fresh_ones(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let stale = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Travado").await?;
    let fresh = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Recente").await?;

    db::query!(
        "UPDATE filing_packages SET status = 'submitting', updated_at = NOW() - INTERVAL '10 minutes'
         WHERE id = {stale.id}"
    )
    .update()
    .await?;
    db::query!("UPDATE filing_packages SET status = 'submitting', updated_at = NOW() WHERE id = {fresh.id}")
        .update()
        .await?;

    SweepStalledFilingSubmissions.handle().await?;

    let stale_after = FilingPackage::find_or_fail(stale.id).await?;
    assert_eq!(stale_after.status, "handoff_required");
    assert!(stale_after.handoff_requires_court_check);
    let attempts = FilingAttempt::query()
        .filter(FilingAttempt::filing_package_id.eq(stale.id))
        .get()
        .await?;
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].error_code.as_deref(), Some("submitting_stalled_timeout"));

    let fresh_after = FilingPackage::find_or_fail(fresh.id).await?;
    assert_eq!(fresh_after.status, "submitting");
    Ok(())
}

#[laravel::test]
async fn handoff_blocks_auto_resend_until_human_records_court_check(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let handed_off = trigger_timeout_handoff(&fx, a1.id).await?;
    let reconfirmed = confirm_package(&handed_off, &fx.lawyer, handed_off.revision, true, None).await?;
    assert!(reconfirmed.handoff_requires_court_check);

    let ok_transport = Arc::new(FakeMniTransport::accept(sample_response("MNI-RETRY-1")));
    let retry_filer = build_mni_filer_arc(fx.lawyer.id, a1.id, ok_transport.clone());
    assert!(
        submit_filing(
            &reconfirmed,
            &fx.legal_case,
            &fx.lawyer,
            reconfirmed.revision,
            None,
            &retry_filer,
        )
        .await
        .is_err()
    );
    assert_eq!(ok_transport.recorded_calls().len(), 0);

    let cleared = record_court_check_via_http(&app, &fx.lawyer, &reconfirmed).await?;
    let after = submit_filing(
        &cleared,
        &fx.legal_case,
        &fx.lawyer,
        cleared.revision,
        None,
        &retry_filer,
    )
    .await?;
    assert!(matches!(after, SubmitOutcome::Filed { .. }));
    assert_eq!(ok_transport.recorded_calls().len(), 1);
    Ok(())
}

async fn trigger_timeout_handoff(fx: &super::AutoFilingFixture, cred_id: i64) -> laravel::Result<FilingPackage> {
    let pkg = prepare_confirmed_package(fx, &fx.lawyer, "Pacote Timeout Handoff").await?;
    let filer = build_mni_filer(
        fx.lawyer.id,
        cred_id,
        FakeMniTransport::fail(MniTransportError::TimeoutAfterSubmit),
    );
    let SubmitOutcome::HandoffRequired { package, .. } =
        submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?
    else {
        panic!("expected HandoffRequired");
    };
    Ok(package)
}

async fn record_court_check_via_http(
    app: &Application,
    lawyer: &app::models::User,
    pkg: &FilingPackage,
) -> laravel::Result<FilingPackage> {
    let url = format!("/erp/juridico/peticionamento/{}/confirmar-conferencia-tribunal", pkg.id);
    app.post(&url)
        .acting_as(lawyer)
        .json(json!({ "revision": pkg.revision, "confirmed_absent": false }))
        .await
        .assert_status(422);
    app.post(&url)
        .acting_as(lawyer)
        .json(json!({ "revision": pkg.revision, "confirmed_absent": true }))
        .await
        .assert_status(302);
    let cleared = FilingPackage::find_or_fail(pkg.id).await?;
    assert!(!cleared.handoff_requires_court_check);
    assert_eq!(cleared.court_checked_by_user_id, Some(lawyer.id));
    assert!(cleared.court_checked_at.is_some());
    Ok(cleared)
}

#[laravel::test]
async fn empty_protocol_and_invalid_timestamp_hand_off_never_file(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let empty_pkg = assert_stub_handoff(
        &fx,
        "Pacote Sem Protocolo",
        "   ",
        laravel::now().timestamp(),
        "missing_protocol_number",
    )
    .await?;
    assert_eq!(empty_pkg.protocol_number_text(), None);

    let fx_future = fixture_with_new_case(&fx, false).await?;
    let future_pkg = assert_stub_handoff(
        &fx_future,
        "Pacote Data Futura",
        "MNI-2026-FUTURO",
        laravel::now().timestamp() + 10.minutes(),
        "invalid_court_timestamp",
    )
    .await?;
    assert_eq!(future_pkg.protocol_number_text().as_deref(), Some("MNI-2026-FUTURO"));
    Ok(())
}

async fn assert_stub_handoff(
    fx: &super::AutoFilingFixture,
    title: &str,
    protocol: &str,
    filed_at: laravel::time::Timestamp,
    expected_code: &str,
) -> laravel::Result<FilingPackage> {
    let pkg = prepare_confirmed_package(fx, &fx.lawyer, title).await?;
    let filer = StubResultFiler {
        result: FilingSubmissionResult {
            protocol_number: protocol.to_string(),
            filed_at,
            receipt_bytes: minimal_pdf(),
            receipt_mime: "application/pdf".to_string(),
            external_reference: None,
            evidence_screenshots: Vec::new(),
        },
    };
    let SubmitOutcome::HandoffRequired {
        error_code, package, ..
    } = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?
    else {
        panic!("expected HandoffRequired({expected_code})");
    };
    assert_eq!(error_code, expected_code);
    assert_eq!(package.status, "handoff_required");
    Ok(package)
}

#[laravel::test]
async fn receipt_storage_failure_keeps_encrypted_protocol_on_handoff_and_allows_manual_receipt(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Falha Recibo").await?;
    let bad_receipt_filer = StubResultFiler {
        result: FilingSubmissionResult {
            protocol_number: "MNI-2026-SAVED-99".to_string(),
            filed_at: laravel::now().timestamp(),
            receipt_bytes: b"not-a-valid-pdf-or-image".to_vec(),
            receipt_mime: "application/pdf".to_string(),
            external_reference: None,
            evidence_screenshots: Vec::new(),
        },
    };
    let out = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &bad_receipt_filer).await?;
    let SubmitOutcome::HandoffRequired {
        package, error_code, ..
    } = out
    else {
        panic!("expected HandoffRequired on receipt storage failure");
    };
    assert_eq!(error_code, "receipt_storage_failed_after_submit");
    assert_eq!(package.protocol_number_text().as_deref(), Some("MNI-2026-SAVED-99"));
    assert_encrypted_protocol_visible_and_recordable(&app, &fx, &package, "MNI-2026-SAVED-99").await
}

async fn assert_encrypted_protocol_visible_and_recordable(
    app: &Application,
    fx: &super::AutoFilingFixture,
    package: &FilingPackage,
    expected_protocol: &str,
) -> laravel::Result<()> {
    let raw_col: Option<String> =
        db::query!("SELECT protocol_number_encrypted FROM filing_packages WHERE id = {package.id}")
            .scalar::<Option<String>>()
            .await?
            .flatten();
    assert!(!raw_col.as_deref().unwrap_or_default().contains(expected_protocol));

    let show = app
        .get(format!("/erp/juridico/peticionamento/{}", package.id))
        .acting_as(&fx.lawyer)
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .await;
    show.assert_status(200);
    assert!(show.text().contains(expected_protocol));

    // Refuses declaring "não consta" when a protocol number was already returned by the court.
    app.post(format!(
        "/erp/juridico/peticionamento/{}/confirmar-conferencia-tribunal",
        package.id
    ))
    .acting_as(&fx.lawyer)
    .json(json!({ "revision": package.revision, "confirmed_absent": true }))
    .await
    .assert_status(422);

    record_manual_receipt_directly(fx, package, expected_protocol).await
}

async fn record_manual_receipt_directly(
    fx: &super::AutoFilingFixture,
    package: &FilingPackage,
    expected_protocol: &str,
) -> laravel::Result<()> {
    let manual = ManualReceiptInput {
        protocol_number: expected_protocol.to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_bytes: minimal_pdf(),
    };
    let filed = submit_filing(
        package,
        &fx.legal_case,
        &fx.lawyer,
        package.revision,
        Some(manual),
        &ManualCourtFiler,
    )
    .await?;
    assert!(matches!(filed, SubmitOutcome::Filed { .. }));
    Ok(())
}

#[laravel::test]
async fn pre_send_errors_do_not_handoff_and_single_endpoint_source_is_used(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote PreSend").await?;

    assert_eq!(verified_mni_endpoint_for_court("5.02"), None);
    assert!(!mni_endpoint_for_court("5.02").unwrap_err().handoff_required);

    let filer = PjeMniCourtFiler::new(
        fx.lawyer.id,
        Some(a1.id),
        Arc::new(LiveMniTransport::default()),
        Arc::new(DisabledCloudA3Signer),
        limiter(),
    );
    let SubmitOutcome::Failed {
        package, error_code, ..
    } = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?
    else {
        panic!("expected pre-send Failed, not HandoffRequired");
    };
    assert_eq!(error_code, "unsupported_court_endpoint");
    assert_eq!(package.status, "confirmed");
    assert!(!package.handoff_requires_court_check);

    let auth = MniClientAuth::CloudA3Signature {
        provider: "birdid".to_string(),
        signature_b64: "sig".to_string(),
    };
    let soap = credentials::SecretBytes::from_string("<soap/>".to_string());
    let live_err = LiveMniTransport::default()
        .send_manifestacao(MOCK_MNI_URL, &soap, auth)
        .await
        .unwrap_err();
    assert!(!map_transport_error(live_err).handoff_required);
    Ok(())
}

fn build_mni_filer(user_id: i64, cred_id: i64, transport: FakeMniTransport) -> PjeMniCourtFiler {
    build_mni_filer_arc(user_id, cred_id, Arc::new(transport))
}

fn build_mni_filer_arc(user_id: i64, cred_id: i64, transport: Arc<FakeMniTransport>) -> PjeMniCourtFiler {
    PjeMniCourtFiler::new(
        user_id,
        Some(cred_id),
        transport,
        Arc::new(DisabledCloudA3Signer),
        limiter(),
    )
    .with_cert_provider(Arc::new(FakeMniCertificateProvider::default()))
    .with_test_endpoint(MOCK_MNI_URL)
}

fn sample_response(protocol: &str) -> MniResponse {
    MniResponse {
        protocol_number: protocol.to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_pdf: minimal_pdf(),
        external_reference: Some("ref".to_string()),
        evidence_screenshots: Vec::new(),
    }
}

fn limiter() -> Arc<CourtFilingRateLimiter> {
    Arc::new(CourtFilingRateLimiter::new(20, 60_000, Arc::new(FakeClock::new(100))))
}
