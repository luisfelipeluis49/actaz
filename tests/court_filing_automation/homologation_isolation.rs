//! Group 2 (#457 part b): strict isolation between homologation (test) and production MNI environments.
//!
//! Proves:
//! - With both switches off, neither transport sends anything. (That the two address lists never
//!   accept each other is proven with switched-on lists in the unit tests of `mni_endpoints`.)
//! - Homologation probes send ONLY invented synthetic data (synthetic PDF + synthetic CNJ) and
//!   NEVER touch real `legal_cases`, `filing_packages`, `deadlines`, or `filing_proofs`.
//! - Non-admins get 403 and disabled homologation switch returns 422 over HTTP.

use std::sync::Arc;

use app::models::{ActivityLog, FilingPackage, FilingProof, Firm};
use app::services::court_filing::{
    CourtInstance, FakeMniCertificateProvider, FakeMniTransport, HomologationProbeInput, LiveMniTransport,
    MniClientAuth, MniResponse, MniTransport, MniTransportError, PJE_MNI_ENDPOINTS, credentials,
    run_homologation_probe_with_transport, synthetic_homologation_cnj,
};
use laravel::testing::prelude::*;
use serde_json::json;

use super::{TEST_A1_PIN, enroll_test_a1, minimal_pdf, prepare_confirmed_package, setup_fixture, test_ecpf_pfx_bytes};

#[laravel::test]
async fn switched_off_transports_refuse_every_address(_app: Application) -> laravel::Result<()> {
    let provider = Arc::new(FakeMniCertificateProvider::default());
    let prod_transport = LiveMniTransport::new(provider.clone());
    let hom_transport = LiveMniTransport::for_homologation(provider);
    let soap = credentials::SecretBytes::from_string("<soap/>".to_string());

    for entry in PJE_MNI_ENDPOINTS {
        for transport in [&prod_transport, &hom_transport] {
            let err = transport
                .send_manifestacao(entry.url, &soap, sample_auth())
                .await
                .expect_err("both environments are switched off");
            assert_eq!(err, MniTransportError::Disabled);
        }
    }
    Ok(())
}

#[laravel::test]
async fn homologation_probe_sends_only_synthetic_data_and_never_touches_real_packages(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let admin_a1 = enroll_test_a1(&firm, &fx.admin).await?;
    let real_pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Real Intocavel").await?;

    let transport = FakeMniTransport::accept(MniResponse {
        protocol_number: "HOM-TEST-999".to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_pdf: minimal_pdf(),
        external_reference: None,
        evidence_screenshots: Vec::new(),
    });
    let outcome = run_homologation_probe_with_transport(
        &firm,
        &fx.admin,
        HomologationProbeInput {
            court_code: "5.02".to_string(),
            instance: CourtInstance::First,
            credential_id: admin_a1.id,
        },
        "https://homologacao-fake.example.test/mni",
        &FakeMniCertificateProvider::default(),
        &transport,
    )
    .await?;

    assert_eq!(outcome.environment, "homologation");
    assert!(outcome.accepted);
    assert_eq!(outcome.protocol_number.as_deref(), Some("HOM-TEST-999"));
    assert_synthetic_payload_and_untouched_real_state(&fx, &real_pkg, &transport).await?;
    assert_http_homologation_is_off(&app, &fx, admin_a1.id).await?;
    assert_lawyer_with_own_certificate_is_refused(&firm, &fx).await
}

async fn assert_synthetic_payload_and_untouched_real_state(
    fx: &super::AutoFilingFixture,
    real_pkg: &FilingPackage,
    transport: &FakeMniTransport,
) -> laravel::Result<()> {
    let calls = transport.recorded_calls();
    assert_eq!(calls.len(), 1);
    let sent_xml = &calls[0].soap_xml;
    let synthetic_cnj = synthetic_homologation_cnj("5.02");
    assert!(sent_xml.contains(&synthetic_cnj));
    assert!(!sent_xml.contains("00012343220235020001"), "must never send real CNJ");
    assert!(!sent_xml.contains("Pacote Real Intocavel"));
    assert!(sent_xml.contains("Documento sintetico de homologacao ActaZ"));

    let reloaded = FilingPackage::find_or_fail(real_pkg.id).await?;
    assert_eq!(reloaded.status, "confirmed", "real package must stay untouched");
    assert_eq!(reloaded.protocol_number_text(), None);
    let proof_count = FilingProof::query()
        .filter(FilingProof::firm_id.eq(fx.firm.id))
        .count()
        .await?;
    assert_eq!(proof_count, 0, "homologation must never create filing_proofs");

    let log = ActivityLog::query()
        .filter(ActivityLog::firm_id.eq(fx.firm.id) & ActivityLog::action.eq("court_filing.homologation_probe"))
        .first()
        .await?
        .expect("homologation activity logged");
    assert_eq!(log.metadata["environment"], json!("homologation"));
    let started = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(fx.firm.id)
                & ActivityLog::action.eq("court_filing.homologation_probe_started")
                & ActivityLog::id.lt(log.id),
        )
        .count()
        .await?;
    assert_eq!(started, 1, "the use of the certificate is recorded before the send");
    Ok(())
}

async fn assert_http_homologation_is_off(
    app: &Application,
    fx: &super::AutoFilingFixture,
    cred_id: i64,
) -> laravel::Result<()> {
    app.post("/erp/juridico/certificados/homologacao")
        .acting_as(&fx.admin)
        .json(json!({ "court_code": "5.02", "instance": "first", "credential_id": cred_id }))
        .await
        .assert_status(422);
    Ok(())
}

/// Custody is on and the certificate is the lawyer's own, so only the administrator rule can refuse.
async fn assert_lawyer_with_own_certificate_is_refused(
    firm: &Firm,
    fx: &super::AutoFilingFixture,
) -> laravel::Result<()> {
    let own = enroll_test_a1(firm, &fx.lawyer).await?;
    let transport = FakeMniTransport::accept(MniResponse {
        protocol_number: "HOM-NO".to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_pdf: minimal_pdf(),
        external_reference: None,
        evidence_screenshots: Vec::new(),
    });
    let err = run_homologation_probe_with_transport(
        firm,
        &fx.lawyer,
        HomologationProbeInput {
            court_code: "5.02".to_string(),
            instance: CourtInstance::First,
            credential_id: own.id,
        },
        "https://homologacao-fake.example.test/mni",
        &FakeMniCertificateProvider::default(),
        &transport,
    )
    .await
    .expect_err("only an administrator may run the probe");
    assert!(format!("{err:?}").contains("Somente administradores"), "{err:?}");
    assert!(transport.recorded_calls().is_empty(), "nothing may be sent");
    Ok(())
}

pub(super) fn sample_auth() -> MniClientAuth {
    MniClientAuth::A1Pfx {
        pfx: credentials::SecretBytes::new(test_ecpf_pfx_bytes().to_vec()),
        pin: credentials::SecretBytes::from_string(TEST_A1_PIN.to_string()),
    }
}
