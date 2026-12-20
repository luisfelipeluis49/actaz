use std::sync::Arc;

use app::models::VaultDocument;
use app::services::court_filing::{
    BrowserFilingOutcome, CourtFilerError, CourtFilingRateLimiter, FakeBrowserFilingRunner, FakeClock,
    FakeCloudA3Signer, FakeMniTransport, MniResponse, MniTransportError, PjeBrowserCourtFiler, PjeMniCourtFiler,
    SubmitOutcome, credentials, mni_endpoint_for_court, submit_filing,
};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{
    AutoFilingFixture, enroll_test_a1, enroll_test_cloud_a3, minimal_pdf, minimal_png, prepare_confirmed_package,
    setup_fixture,
};

#[laravel::test]
async fn pje_mni_prefers_cloud_a3_and_stores_receipt_and_sealed_evidence(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(true).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let _a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let _a3 = enroll_test_cloud_a3(firm.id, &fx.lawyer).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Petição PJe MNI Sigilosa").await?;

    let transport = Arc::new(FakeMniTransport::accept(sample_mni_response("MNI-2026-0001", true)));
    let signer = Arc::new(FakeCloudA3Signer::succeeding());
    let filer = PjeMniCourtFiler::new(fx.lawyer.id, None, transport.clone(), signer.clone(), limiter(5));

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
    assert_evidence_and_usage_log(&fx, pkg.id, "signed_hash").await
}

#[laravel::test]
async fn pje_mni_falls_back_to_a1_and_hands_off_on_block_or_rate_limit(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let _a1 = enroll_test_a1(&firm, &fx.lawyer).await?;

    let transport_ok = Arc::new(FakeMniTransport::accept(sample_mni_response("MNI-A1-002", false)));
    let filer_ok = PjeMniCourtFiler::new(
        fx.lawyer.id,
        None,
        transport_ok.clone(),
        Arc::new(FakeCloudA3Signer::succeeding()),
        limiter(1),
    );
    let pkg1 = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote A1").await?;
    let out1 = submit_filing(&pkg1, &fx.legal_case, &fx.lawyer, pkg1.revision, None, &filer_ok).await?;
    assert!(matches!(out1, SubmitOutcome::Filed { .. }));
    assert_eq!(transport_ok.recorded_calls()[0].auth_kind, "a1_pfx");

    let pkg2 = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Rate Limit").await?;
    assert_handoff(&fx, &pkg2, &filer_ok, "court_rate_limited").await?;

    let pkg3 = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Block").await?;
    let filer_block = PjeMniCourtFiler::new(
        fx.lawyer.id,
        None,
        Arc::new(FakeMniTransport::fail(MniTransportError::CaptchaOrBlock)),
        Arc::new(FakeCloudA3Signer::succeeding()),
        limiter(5),
    );
    assert_handoff(&fx, &pkg3, &filer_block, "captcha_or_block").await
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

    assert_browser_handoff(&fx, BrowserFilingOutcome::CaptchaDetected, "Pacote Captcha").await?;
    assert_browser_handoff(&fx, BrowserFilingOutcome::CourtBlocked, "Pacote Blocked").await
}

#[laravel::test]
async fn bot_endpoint_rejects_disabled_channel(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Disabled").await?;
    app.post(format!("/erp/juridico/peticionamento/{}/protocolar-bot", pkg.id))
        .acting_as(&fx.lawyer)
        .json(json!({ "channel": "pje_mni", "revision": pkg.revision }))
        .await
        .assert_status(422);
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

    assert_eq!(
        mni_endpoint_for_court("5.02"),
        Ok("https://pje.trt2.jus.br/primeirograu/intercomunicacao")
    );
    for bad in ["8.26", "evil.example#", "5.02.attacker.test", ""] {
        assert_eq!(
            mni_endpoint_for_court(bad),
            Err(CourtFilerError::handoff("unsupported_court_endpoint"))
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
