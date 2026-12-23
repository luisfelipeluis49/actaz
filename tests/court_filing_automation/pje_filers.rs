use std::sync::Arc;

use app::models::{FilingAttempt, FilingPackage, VaultDocument};
use app::services::court_filing::{
    BrowserFilingOutcome, ChannelCapabilities, CourtFilerError, CourtFilingRateLimiter, FakeBrowserFilingRunner,
    FakeClock, FakeCloudA3Signer, FakeMniCertificateProvider, FakeMniTransport, MniResponse, MniTransportError,
    PJE_MNI_CHANNEL, PjeBrowserCourtFiler, PjeMniCourtFiler, SubmitOutcome, credentials, evaluate_availability,
    mni_endpoint_for_court, pje_mni, runnable_channels_for, submit_filing,
};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{
    AutoFilingFixture, enroll_test_a1, enroll_test_cloud_a3, fixture_with_new_case, minimal_pdf, minimal_png,
    prepare_confirmed_package, setup_fixture,
};

const MOCK_MNI_URL: &str = "https://mock-pje.example.test/pje/intercomunicacao";

#[laravel::test]
async fn pje_mni_prefers_cloud_a3_and_stores_receipt_and_sealed_evidence(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(true).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let _a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let _a3 = enroll_test_cloud_a3(firm.id, &fx.lawyer).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Petição PJe MNI Sigilosa").await?;

    let transport = Arc::new(FakeMniTransport::accept(sample_mni_response("MNI-2026-0001", true)));
    let signer = Arc::new(FakeCloudA3Signer::succeeding());
    let filer = PjeMniCourtFiler::new(fx.lawyer.id, None, transport.clone(), signer.clone(), limiter(5))
        .with_test_endpoint(MOCK_MNI_URL);

    let outcome = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?;
    let SubmitOutcome::Filed { package: filed, .. } = outcome else {
        panic!("expected Filed");
    };
    assert_eq!(filed.status, "filed");
    assert_eq!(filed.protocol_number_text().as_deref(), Some("MNI-2026-0001"));
    assert_eq!(signer.recorded_calls().len(), 1);
    assert_eq!(transport.recorded_calls()[0].auth_kind, "cloud_a3");
    assert!(
        transport.recorded_calls()[0]
            .soap_xml
            .contains("entregarManifestacaoProcessual")
    );
    assert!(transport.recorded_calls()[0].soap_xml.contains("nivelSigilo=\"1\""));
    assert_evidence_and_usage_log(&fx, pkg.id, "signed_hash").await
}

#[laravel::test]
async fn pje_mni_falls_back_to_a1_and_hands_off_on_block_or_rate_limit(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let _a1 = enroll_test_a1(&firm, &fx.lawyer).await?;

    let transport_ok = Arc::new(FakeMniTransport::accept(sample_mni_response("MNI-A1-002", false)));
    let filer_ok = make_mni_filer(fx.lawyer.id, transport_ok.clone(), 1);
    let pkg1 = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote A1").await?;
    let out1 = submit_filing(&pkg1, &fx.legal_case, &fx.lawyer, pkg1.revision, None, &filer_ok).await?;
    assert!(matches!(out1, SubmitOutcome::Filed { .. }));
    assert_eq!(transport_ok.recorded_calls()[0].auth_kind, "a1_pfx");

    let pkg2 = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Rate Limit").await?;
    let rate_out = submit_filing(&pkg2, &fx.legal_case, &fx.lawyer, pkg2.revision, None, &filer_ok).await?;
    assert!(matches!(
        rate_out,
        SubmitOutcome::Failed { ref error_code, ref package, .. }
            if error_code == "court_rate_limited"
                && package.status == "confirmed"
                && !package.handoff_requires_court_check
    ));

    let pkg3 = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Block").await?;
    let filer_block = make_mni_filer(
        fx.lawyer.id,
        Arc::new(FakeMniTransport::fail(MniTransportError::CaptchaOrBlock)),
        5,
    );
    assert_handoff(&fx, &pkg3, &filer_block, "captcha_or_block").await
}

fn make_mni_filer(user_id: i64, transport: Arc<FakeMniTransport>, capacity: u32) -> PjeMniCourtFiler {
    PjeMniCourtFiler::new(
        user_id,
        None,
        transport,
        Arc::new(FakeCloudA3Signer::succeeding()),
        limiter(capacity),
    )
    .with_cert_provider(Arc::new(FakeMniCertificateProvider::default()))
    .with_test_endpoint(MOCK_MNI_URL)
}

#[laravel::test]
async fn pje_browser_succeeds_and_strictly_hands_off_on_captcha_or_block(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let _a3 = enroll_test_cloud_a3(fx.firm.id, &fx.lawyer).await?;

    let runner_ok = Arc::new(FakeBrowserFilingRunner::with_outcome(BrowserFilingOutcome::Submitted {
        protocol_number: "RPA-2026-555".to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_pdf: minimal_pdf(),
        external_reference: Some("rpa-ref-555".to_string()),
        evidence_screenshots: vec![minimal_png()],
    }));
    let pkg1 = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote RPA Ok").await?;
    let filer_ok = PjeBrowserCourtFiler::new(fx.lawyer.id, None, runner_ok, limiter(5));
    let out1 = submit_filing(&pkg1, &fx.legal_case, &fx.lawyer, pkg1.revision, None, &filer_ok).await?;
    assert!(matches!(out1, SubmitOutcome::Filed { .. }));
    assert_evidence_and_usage_log(&fx, pkg1.id, "rpa_auth").await?;

    let fx_captcha = fixture_with_new_case(&fx, false).await?;
    assert_browser_handoff(&fx_captcha, BrowserFilingOutcome::CaptchaDetected, "Pacote Captcha").await?;
    let fx_blocked = fixture_with_new_case(&fx, false).await?;
    assert_browser_handoff(&fx_blocked, BrowserFilingOutcome::CourtBlocked, "Pacote Blocked").await
}

#[laravel::test]
async fn bot_endpoint_refuses_unrunnable_channels_before_entering_submitting(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let a3 = enroll_test_cloud_a3(firm.id, &fx.lawyer).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Disabled").await?;

    for payload in [
        json!({ "channel": "pje_mni", "credential_id": a1.id, "revision": pkg.revision }),
        json!({ "channel": "pje_mni", "credential_id": a3.id, "revision": pkg.revision }),
        json!({ "channel": "pje_browser", "credential_id": a1.id, "revision": pkg.revision }),
    ] {
        app.post(format!("/erp/juridico/peticionamento/{}/protocolar-bot", pkg.id))
            .acting_as(&fx.lawyer)
            .json(payload)
            .await
            .assert_status(422);
    }

    let after = FilingPackage::find_or_fail(pkg.id).await?;
    assert_eq!(after.status, "confirmed");
    assert_eq!(after.revision, pkg.revision);
    let attempts = FilingAttempt::query()
        .filter(FilingAttempt::filing_package_id.eq(pkg.id))
        .count()
        .await?;
    assert_eq!(attempts, 0);
    Ok(())
}

#[laravel::test]
async fn post_send_unclear_mni_errors_become_handoff_required_never_retryable(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let _a1 = enroll_test_a1(&firm, &fx.lawyer).await?;

    let unclear_errors = [
        (MniTransportError::TimeoutAfterSubmit, "timeout_after_submit"),
        (MniTransportError::ConnectionLost, "connection_lost_after_submit"),
        (MniTransportError::UnreadableReply, "unreadable_court_reply"),
        (MniTransportError::ResponseTooLarge, "court_reply_too_large"),
        (MniTransportError::MissingProtocolNumber, "missing_protocol_number"),
        (MniTransportError::Fault("soap_server_fault"), "soap_server_fault"),
        (MniTransportError::RateLimited, "court_rate_limited"),
    ];
    for (err, expected_code) in unclear_errors {
        let case_fx = fixture_with_new_case(&fx, false).await?;
        assert_unclear_mni_error_hands_off(&case_fx, err, expected_code).await?;
    }

    let pre_send = pje_mni::map_transport_error(MniTransportError::PreSend {
        code: "dns_failed_before_send",
        retryable: true,
    });
    assert!(!pre_send.handoff_required);
    assert!(pre_send.retryable);
    Ok(())
}

async fn assert_unclear_mni_error_hands_off(
    fx: &AutoFilingFixture,
    err: MniTransportError,
    expected_code: &str,
) -> laravel::Result<()> {
    let mapped = pje_mni::map_transport_error(err.clone());
    assert!(mapped.handoff_required, "{expected_code} must require handoff");
    assert!(!mapped.retryable, "{expected_code} must never be retryable");
    let pkg = prepare_confirmed_package(fx, &fx.lawyer, expected_code).await?;
    let filer = PjeMniCourtFiler::new(
        fx.lawyer.id,
        None,
        Arc::new(FakeMniTransport::fail(err)),
        Arc::new(FakeCloudA3Signer::succeeding()),
        limiter(10),
    )
    .with_cert_provider(Arc::new(FakeMniCertificateProvider::default()))
    .with_test_endpoint(MOCK_MNI_URL);
    assert_handoff(fx, &pkg, &filer, expected_code).await
}

#[laravel::test]
async fn runnable_channels_evaluates_firm_opt_in_and_excludes_cloud_a3(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let a3 = enroll_test_cloud_a3(firm.id, &fx.lawyer).await?;

    // Runtime check never offers MNI while switch is off / court endpoints remain unhomologated.
    let runtime = runnable_channels_for("5.02", "pje", &firm, fx.lawyer.id).await?;
    assert!(runtime.channels.is_empty());

    let caps = ChannelCapabilities {
        mni_switch_on: true,
        mni_implemented: true,
        mni_endpoint_verified: true,
        cloud_a3_available: false,
        browser_implemented: false,
        firm_a1_custody_enabled: true,
    };
    let now = laravel::now().timestamp();
    let only_a3 = evaluate_availability("pje", &caps, vec![a3.clone()], now);
    assert!(only_a3.channels.is_empty());
    assert_eq!(only_a3.unavailable_reason, Some("cloud_a3_unavailable"));

    let with_a1 = evaluate_availability("pje", &caps, vec![a3, a1.clone()], now);
    assert_eq!(with_a1.channels, vec![PJE_MNI_CHANNEL]);
    assert_eq!(with_a1.runnable_credentials.len(), 1);
    assert_eq!(with_a1.runnable_credentials[0].id, a1.id);
    Ok(())
}

#[laravel::test]
async fn bot_endpoint_rejects_non_pje_court_system_and_mni_allowlist_blocks_unknown_codes(
    app: Application,
) -> laravel::Result<()> {
    let mut fx = setup_fixture(false).await?;
    let mut text = fx.legal_case.text();
    text.case_number = Some("1000123-35.2024.8.26.0100".to_string());
    fx.legal_case.write_text(text, false).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote e-SAJ TJSP").await?;
    assert_eq!(pkg.court_system, "esaj");

    let resp = app
        .post(format!("/erp/juridico/peticionamento/{}/protocolar-bot", pkg.id))
        .acting_as(&fx.lawyer)
        .json(json!({ "channel": "pje_mni", "revision": pkg.revision }))
        .await;
    resp.assert_status(422);
    assert!(resp.text().contains("court_system"));

    // Unverified/unhomologated entries and non-PJe courts (including TJSP 8.26) fail before sending.
    for code in ["5.02", "8.26", "evil.example#", "5.02.attacker.test", ""] {
        assert_eq!(
            mni_endpoint_for_court(code),
            Err(CourtFilerError::failure("unsupported_court_endpoint", false))
        );
    }
    Ok(())
}

fn limiter(capacity: u32) -> Arc<CourtFilingRateLimiter> {
    Arc::new(CourtFilingRateLimiter::new(
        capacity,
        60_000,
        Arc::new(FakeClock::new(100)),
    ))
}

fn sample_mni_response(protocol: &str, with_screenshot: bool) -> MniResponse {
    MniResponse {
        protocol_number: protocol.to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_pdf: minimal_pdf(),
        external_reference: Some("mni-ext-01".to_string()),
        evidence_screenshots: if with_screenshot {
            vec![minimal_png()]
        } else {
            Vec::new()
        },
    }
}

async fn assert_handoff(
    fx: &AutoFilingFixture,
    pkg: &app::models::FilingPackage,
    filer: &dyn app::services::court_filing::CourtFiler,
    expected_code: &str,
) -> laravel::Result<()> {
    let out = submit_filing(pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, filer).await?;
    let SubmitOutcome::HandoffRequired { error_code, .. } = out else {
        panic!("expected HandoffRequired ({expected_code})");
    };
    assert_eq!(error_code, expected_code);
    Ok(())
}

async fn assert_browser_handoff(
    fx: &AutoFilingFixture,
    outcome: BrowserFilingOutcome,
    title: &str,
) -> laravel::Result<()> {
    let pkg = prepare_confirmed_package(fx, &fx.lawyer, title).await?;
    let runner = Arc::new(FakeBrowserFilingRunner::with_outcome(outcome));
    let filer = PjeBrowserCourtFiler::new(fx.lawyer.id, None, runner.clone(), limiter(5));
    assert_handoff(fx, &pkg, &filer, "captcha_or_block").await?;
    assert_eq!(runner.recorded_calls().len(), 1);
    Ok(())
}

async fn assert_evidence_and_usage_log(fx: &AutoFilingFixture, package_id: i64, action: &str) -> laravel::Result<()> {
    let evidence_docs = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(fx.firm.id)
                & VaultDocument::legal_case_id.eq(Some(fx.legal_case.id))
                & VaultDocument::kind.eq("evidence"),
        )
        .get()
        .await?;
    assert!(!evidence_docs.is_empty());
    assert!(evidence_docs[0].retention_obligation);
    let logs = db::query!(
        "SELECT COUNT(*) FROM certificate_usage_logs
         WHERE firm_id = {fx.firm.id} AND filing_package_id = {package_id} AND action = {action} AND outcome = 'ok'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(logs, Some(1));
    Ok(())
}
