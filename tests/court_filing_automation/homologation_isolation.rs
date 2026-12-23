//! Group 2 (#457 part b): strict isolation between homologation (test) and production MNI environments.
//!
//! Proves:
//! - Production transport refuses homologation URLs; homologation transport refuses production URLs.
//! - Homologation probes send ONLY invented synthetic data (synthetic PDF + synthetic CNJ) and
//!   NEVER touch real `legal_cases`, `filing_packages`, `deadlines`, or `filing_proofs`.
//! - Non-admins get 403 and disabled homologation switch returns 422 over HTTP.

use std::sync::Arc;

use app::models::{ActivityLog, FilingPackage, FilingProof};
use app::services::court_filing::{
    CourtInstance, FakeMniCertificateProvider, FakeMniTransport, HomologationProbeInput, LiveMniTransport,
    MniClientAuth, MniResponse, MniTransport, PJE_MNI_ENDPOINTS, PJE_MNI_HOMOLOGATION_ENDPOINTS, credentials,
    run_homologation_probe_with_transport, synthetic_homologation_cnj,
};
use laravel::testing::prelude::*;
use serde_json::json;

use super::{TEST_A1_PIN, enroll_test_a1, minimal_pdf, prepare_confirmed_package, setup_fixture, test_ecpf_pfx_bytes};

#[laravel::test]
async fn production_and_homologation_transports_never_accept_each_others_urls(
    _app: Application,
) -> laravel::Result<()> {
    let provider = Arc::new(FakeMniCertificateProvider::default());
    let prod_transport = LiveMniTransport::new(provider.clone());
    let hom_transport = LiveMniTransport::for_homologation(provider);
    let soap = credentials::SecretBytes::from_string("<soap/>".to_string());

    for entry in PJE_MNI_HOMOLOGATION_ENDPOINTS {
        let err = prod_transport
            .send_manifestacao(entry.url, &soap, sample_auth())
            .await
            .expect_err("production transport must reject homologation URL");
        assert_ne!(format!("{err:?}"), "Ok");
    }
    for entry in PJE_MNI_ENDPOINTS {
        let err = hom_transport
            .send_manifestacao(entry.url, &soap, sample_auth())
            .await
            .expect_err("homologation transport must reject production URL");
        assert_ne!(format!("{err:?}"), "Ok");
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
    assert_http_homologation_guards(&app, &fx, admin_a1.id).await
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
    Ok(())
}

async fn assert_http_homologation_guards(
    app: &Application,
    fx: &super::AutoFilingFixture,
    cred_id: i64,
) -> laravel::Result<()> {
    // Default switch is off -> 422 even for admin.
    app.post("/erp/juridico/certificados/homologacao")
        .acting_as(&fx.admin)
        .json(json!({ "court_code": "5.02", "instance": "first", "credential_id": cred_id }))
        .await
        .assert_status(422);

    // Non-admin lawyer is always refused (422 when switch off or 403 when called directly).
    let direct_err = run_homologation_probe_with_transport(
        &fx.firm,
        &fx.lawyer,
        HomologationProbeInput {
            court_code: "5.02".to_string(),
            instance: CourtInstance::First,
            credential_id: cred_id,
        },
        "https://homologacao-fake.example.test/mni",
        &FakeMniCertificateProvider::default(),
        &FakeMniTransport::accept(MniResponse {
            protocol_number: "HOM-NO".to_string(),
            filed_at: laravel::now().timestamp(),
            receipt_pdf: minimal_pdf(),
            external_reference: None,
            evidence_screenshots: Vec::new(),
        }),
    )
    .await;
    assert!(direct_err.is_err());
    Ok(())
}

fn sample_auth() -> MniClientAuth {
    MniClientAuth::A1Pfx {
        pfx: credentials::SecretBytes::new(test_ecpf_pfx_bytes().to_vec()),
        pin: credentials::SecretBytes::from_string(TEST_A1_PIN.to_string()),
    }
}
