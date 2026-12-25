//! The date and time a court gave stay with its number (#457): a filing at 23:50 of the last day that is registered by
//! hand the next morning was still in time.

use std::sync::Arc;

use app::models::{FilingAttempt, FilingPackage};
use app::services::court_filing::{
    CourtFilingRateLimiter, DisabledCloudA3Signer, FakeClock, FakeMniCertificateProvider, FakeMniTransport,
    MniResponse, MniTransportError, PjeMniCourtFiler, SubmitOutcome, parse_mni_datetime, submit_filing,
};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use super::after_second_review::fixture_with_a1;
use super::{AutoFilingFixture, minimal_pdf, prepare_confirmed_package};
use crate::assisted_filing::multipart_receipt_body;

fn ten_to_midnight() -> Timestamp {
    parse_mni_datetime("20260115235000").expect("date")
}

async fn send_to(
    fx: &AutoFilingFixture,
    credential_id: i64,
    pkg: &FilingPackage,
    court: FakeMniTransport,
) -> laravel::Result<SubmitOutcome> {
    let filer = PjeMniCourtFiler::new(
        fx.lawyer.id,
        Some(credential_id),
        Arc::new(court),
        Arc::new(DisabledCloudA3Signer),
        Arc::new(CourtFilingRateLimiter::new(20, 60_000, Arc::new(FakeClock::new(100)))),
    )
    .with_cert_provider(Arc::new(FakeMniCertificateProvider::default()))
    .with_test_endpoint("https://mock-pje.example.test/pje/intercomunicacao");
    submit_filing(pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await
}

/// The court accepted the petition and gave its time, but the receipt was missing.
async fn package_without_receipt(
    number: &str,
    court_time: Timestamp,
) -> laravel::Result<(AutoFilingFixture, FilingPackage)> {
    let (fx, a1) = fixture_with_a1().await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Last minutes").await?;
    let answer = MniTransportError::HandoffWithProtocol {
        code: "missing_court_receipt",
        protocol_number: number.to_owned(),
        protocol_unconfirmed: false,
        secondary_protocol: None,
        court_message: None,
        filed_at: Some(court_time),
    };
    let outcome = send_to(&fx, a1.id, &pkg, FakeMniTransport::fail(answer)).await?;
    let SubmitOutcome::HandoffRequired { package, attempt, .. } = outcome else {
        panic!("a person must add the receipt");
    };
    assert_eq!(attempt.court_filed_at, Some(court_time));
    Ok((fx, package))
}

async fn register_by_hand(
    app: &Application,
    fx: &AutoFilingFixture,
    pkg: &FilingPackage,
    number: &str,
) -> laravel::Result<FilingPackage> {
    let boundary = "court-time";
    let body = multipart_receipt_body(boundary, pkg.revision, number, None, &minimal_pdf());
    app.post(format!("/erp/juridico/peticionamento/{}/protocolar", pkg.id))
        .acting_as(&fx.lawyer)
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(body)
        .await
        .assert_valid(&[])
        .assert_redirect();
    let filed = FilingPackage::find_or_fail(pkg.id).await?;
    assert_eq!(filed.status, "filed");
    Ok(filed)
}

#[laravel::test]
async fn a_blank_date_uses_the_time_the_court_gave(app: Application) -> laravel::Result<()> {
    let (fx, pkg) = package_without_receipt("PROT-2350", ten_to_midnight()).await?;
    let page = app
        .get(format!("/erp/juridico/peticionamento/{}", pkg.id))
        .acting_as(&fx.lawyer)
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(&app).await)
        .await;
    page.assert_ok();
    let page: Value = serde_json::from_str(&page.text())?;
    assert_eq!(
        page["props"]["package"]["court_filed_at"],
        json!("2026-01-16T02:50:00Z")
    );
    assert_eq!(
        page["props"]["attempts"][0]["court_filed_at"],
        json!("2026-01-16T02:50:00Z")
    );

    let filed = register_by_hand(&app, &fx, &pkg, "prot-2350").await?;
    assert_eq!(filed.filed_at, Some(ten_to_midnight()));
    Ok(())
}

/// No filing can be registered with a time in the future, so a blank date must not take one from a court whose clock is
/// ahead.
#[laravel::test]
async fn a_court_time_in_the_future_is_not_used(app: Application) -> laravel::Result<()> {
    // Whole seconds: the database keeps no nanoseconds.
    let ahead = Timestamp::from_second(laravel::now().timestamp().as_second() + 1_800).expect("date");
    let (fx, pkg) = package_without_receipt("PROT-AHEAD-1", ahead).await?;
    let filed = register_by_hand(&app, &fx, &pkg, "PROT-AHEAD-1").await?;
    let filed_at = filed.filed_at.expect("date");
    assert!(filed_at < ahead, "{filed_at} is the time of the court");
    Ok(())
}

/// The time belongs to one number, so it never dates another one.
#[laravel::test]
async fn another_number_does_not_get_that_time(app: Application) -> laravel::Result<()> {
    let (fx, a1) = fixture_with_a1().await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Two numbers").await?;
    let answer = MniTransportError::HandoffWithProtocol {
        code: "mni_http_server_error",
        protocol_number: "PROT-FIRST-1".to_owned(),
        protocol_unconfirmed: true,
        secondary_protocol: None,
        court_message: None,
        filed_at: Some(ten_to_midnight()),
    };
    send_to(&fx, a1.id, &pkg, FakeMniTransport::fail(answer)).await?;
    let pkg = FilingPackage::find_or_fail(pkg.id).await?;
    let filed = register_by_hand(&app, &fx, &pkg, "PROT-SECOND-2").await?;
    assert_ne!(filed.filed_at, Some(ten_to_midnight()));
    Ok(())
}

/// The number is saved before the receipt is stored, and a crash between the two must not cost the time.
#[laravel::test]
async fn the_time_is_saved_together_with_a_confirmed_number(_app: Application) -> laravel::Result<()> {
    let (fx, a1) = fixture_with_a1().await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Accepted").await?;
    let court = FakeMniTransport::accept(MniResponse {
        protocol_number: "PROT-OK-1".to_owned(),
        filed_at: ten_to_midnight(),
        receipt_pdf: minimal_pdf(),
        external_reference: None,
        evidence_screenshots: Vec::new(),
    });
    let outcome = send_to(&fx, a1.id, &pkg, court).await?;
    assert!(matches!(outcome, SubmitOutcome::Filed { .. }));
    let filed = FilingPackage::find_or_fail(pkg.id).await?;
    assert_eq!(filed.court_filed_at, Some(ten_to_midnight()));
    let attempt = FilingAttempt::query()
        .filter(FilingAttempt::filing_package_id.eq(pkg.id))
        .first_or_fail()
        .await?;
    assert_eq!(attempt.court_filed_at, Some(ten_to_midnight()));
    Ok(())
}
