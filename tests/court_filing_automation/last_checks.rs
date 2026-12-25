//! Checks that protect a petition right before it leaves (#457). Each of these tests fails when its check is removed.

use std::sync::Arc;
use std::time::Duration;

use app::models::{FilingCredential, FilingMemberCpf, FilingPackage};
use app::services::certificates::{LoadedA1Certificate, SecretBytes as CertificateBytes};
use app::services::court_filing::credentials;
use app::services::court_filing::{
    BoxFuture, CourtFilingRateLimiter, CourtInstance, DisabledCloudA3Signer, FakeClock, FakeMniCertificateProvider,
    FakeMniTransport, HomologationProbeInput, MniClientAuth, MniResponse, MniTransport, MniTransportError,
    PjeMniCourtFiler, PreparedMniSend, SubmitOutcome, run_homologation_probe_with_transport, submit_filing,
};
use laravel::db;
use laravel::testing::prelude::*;
use tokio::sync::Notify;

use super::after_second_review::fixture_with_a1;
use super::{
    AutoFilingFixture, TEST_A1_CPF, enroll_a1_file, enroll_test_a1, fixture_with_new_case, generate_ecpf_of,
    minimal_pdf, prepare_confirmed_package, prepare_confirmed_package_of, put_cpf_on_file, setup_fixture,
    test_ecpf_pfx_bytes,
};
use crate::certificates::pfx_openssl;

const OWN_CPF: &str = "52998224725";
const OTHER_CPF: &str = "11144477735";

fn accepting_court() -> FakeMniTransport {
    FakeMniTransport::accept(MniResponse {
        protocol_number: "PROT-LEFT-1".to_owned(),
        filed_at: laravel::now().timestamp(),
        receipt_pdf: minimal_pdf(),
        external_reference: None,
        evidence_screenshots: Vec::new(),
    })
}

fn filer(fx: &AutoFilingFixture, credential: &FilingCredential, transport: Arc<dyn MniTransport>) -> PjeMniCourtFiler {
    PjeMniCourtFiler::new(
        fx.lawyer.id,
        Some(credential.id),
        transport,
        Arc::new(DisabledCloudA3Signer),
        Arc::new(CourtFilingRateLimiter::new(20, 60_000, Arc::new(FakeClock::new(100)))),
    )
    .with_cert_provider(Arc::new(FakeMniCertificateProvider::default()))
    .with_test_endpoint("https://mock-pje.example.test/pje/intercomunicacao")
}

async fn assert_refused(
    fx: &AutoFilingFixture,
    credential: &FilingCredential,
    pkg: &FilingPackage,
    expected: &str,
) -> laravel::Result<()> {
    let court = Arc::new(accepting_court());
    let filer = filer(fx, credential, court.clone());
    let outcome = submit_filing(pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?;
    let SubmitOutcome::Failed {
        package, error_code, ..
    } = outcome
    else {
        panic!("nothing was sent, so this is a plain failure");
    };
    assert_eq!((error_code.as_str(), package.status.as_str()), (expected, "confirmed"));
    assert!(court.recorded_calls().is_empty());
    Ok(())
}

/// As a certificate that was stored before the CPF rule: the CPF on file is not the one inside it, or there is none.
#[laravel::test]
async fn a_certificate_of_another_person_sends_nothing(_app: Application) -> laravel::Result<()> {
    let (fx, a1) = fixture_with_a1().await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Certificate of another").await?;
    put_cpf_on_file(fx.firm.id, fx.lawyer.id, OTHER_CPF).await?;
    assert_refused(&fx, &a1, &pkg, "certificate_cpf_mismatch").await?;

    forget_cpf(&fx, fx.lawyer.id).await?;
    let pkg = FilingPackage::find_or_fail(pkg.id).await?;
    assert_refused(&fx, &a1, &pkg, "certificate_cpf_not_recorded").await
}

async fn forget_cpf(fx: &AutoFilingFixture, user_id: i64) -> laravel::Result<()> {
    let firm_id = fx.firm.id;
    db::query!("DELETE FROM filing_member_cpfs WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .delete()
        .await?;
    Ok(())
}

#[laravel::test]
async fn a_test_send_refuses_the_certificate_of_another_person_too(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.admin).await?;
    // The same send leaves when the CPF is right, so only the CPF can stop the first one.
    for (recorded, arrives) in [(OTHER_CPF, 0), (TEST_A1_CPF, 1)] {
        put_cpf_on_file(firm.id, fx.admin.id, recorded).await?;
        let court = accepting_court();
        let sent = run_homologation_probe_with_transport(
            &firm,
            &fx.admin,
            HomologationProbeInput {
                court_code: "5.02".to_owned(),
                instance: CourtInstance::First,
                credential_id: a1.id,
            },
            "https://mock-pje-hom.example.test/pje/intercomunicacao",
            &FakeMniCertificateProvider::default(),
            &court,
        )
        .await;
        assert_eq!((sent.is_ok(), court.recorded_calls().len()), (arrives == 1, arrives));
    }
    Ok(())
}

#[laravel::test]
async fn the_first_cpf_must_be_the_one_of_the_active_certificate(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    put_cpf_on_file(firm.id, fx.lawyer.id, OWN_CPF).await?;
    enroll_a1_file(&firm, &fx.lawyer, generate_ecpf_of(OWN_CPF).pfx_bytes).await?;
    forget_cpf(&fx, fx.lawyer.id).await?;

    let refused = credentials::record_member_cpf(&firm, &fx.admin, fx.lawyer.id, OTHER_CPF).await;
    assert!(refused.is_err(), "the active certificate has another CPF");
    assert!(FilingMemberCpf::for_member(firm.id, fx.lawyer.id).await?.is_none());

    credentials::record_member_cpf(&firm, &fx.admin, fx.lawyer.id, OWN_CPF).await?;
    assert!(FilingMemberCpf::for_member(firm.id, fx.lawyer.id).await?.is_some());
    Ok(())
}

/// Two slow files keep the certificate reader busy, so the CPF changes after it was compared for the first time and
/// before the certificate is stored.
#[laravel::test]
async fn a_cpf_corrected_while_the_certificate_is_read_stops_the_storing(_app: Application) -> laravel::Result<()> {
    const PASSWORD: &str = "fila-2026";
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    put_cpf_on_file(firm.id, fx.lawyer.id, TEST_A1_CPF).await?;
    let slow_file = pfx_openssl::export(PASSWORD, &["-iter", "30000"]);
    let certificate = test_ecpf_pfx_bytes().to_vec();
    let mut before_us = tokio::task::JoinSet::new();
    for _ in 0..2 {
        let file = CertificateBytes::new(slow_file.clone());
        let now = laravel::now().timestamp();
        before_us.spawn(async move {
            let password = CertificateBytes::from_string(PASSWORD.to_owned());
            LoadedA1Certificate::open_async(file, password, now).await.is_ok()
        });
    }
    tokio::time::sleep(Duration::from_millis(20)).await;
    let correction = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        put_cpf_on_file(firm.id, fx.lawyer.id, OTHER_CPF).await
    };
    let (stored, corrected) = tokio::join!(enroll_a1_file(&firm, &fx.lawyer, certificate), correction);
    corrected?;
    assert!(stored.is_err(), "the CPF on file is another one now");
    let kept = FilingCredential::query()
        .filter(FilingCredential::firm_id.eq(firm.id))
        .count()
        .await?;
    assert_eq!(kept, 0);
    Ok(())
}

/// Says when it was asked to open the certificate, and never opens it.
struct NeverReady(Notify);

impl MniTransport for NeverReady {
    fn prepare<'a>(
        &'a self,
        _endpoint: &'a str,
        _client_auth: MniClientAuth,
    ) -> BoxFuture<'a, Result<Box<dyn PreparedMniSend + 'a>, MniTransportError>> {
        Box::pin(async move {
            self.0.notify_one();
            std::future::pending::<()>().await;
            unreachable!()
        })
    }
}

/// A petition over 1 MiB, the size from which a send needs one of the few places.
fn large_pdf() -> Vec<u8> {
    let mut pdf = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n% ".to_vec();
    pdf.extend(std::iter::repeat_n(b'x', 1024 * 1024));
    pdf.extend_from_slice(b"\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n");
    pdf
}

#[laravel::test]
async fn a_third_large_petition_of_a_firm_waits_and_is_not_sent(_app: Application) -> laravel::Result<()> {
    let (first, a1) = fixture_with_a1().await?;
    let mut fixtures = Vec::new();
    for _ in 0..3 {
        let fx = fixture_with_new_case(&first, false).await?;
        let pkg = prepare_confirmed_package_of(&fx, &fx.lawyer, "Large petition", large_pdf()).await?;
        fixtures.push((fx, pkg));
    }
    let transport = Arc::new(NeverReady(Notify::new()));
    let filers = [
        filer(&first, &a1, transport.clone()),
        filer(&first, &a1, transport.clone()),
    ];
    // Both hold their place for as long as these two exist.
    let mut holding = Vec::new();
    for ((fx, pkg), filer) in fixtures.iter().zip(&filers) {
        let mut send = Box::pin(submit_filing(
            pkg,
            &fx.legal_case,
            &fx.lawyer,
            pkg.revision,
            None,
            filer,
        ));
        tokio::select! {
            _ = &mut send => panic!("this send never ends"),
            () = transport.0.notified() => {}
        }
        holding.push(send);
    }
    let (fx, pkg) = &fixtures[2];
    assert_refused(fx, &a1, pkg, "mni_server_busy").await?;
    drop(holding);
    Ok(())
}
