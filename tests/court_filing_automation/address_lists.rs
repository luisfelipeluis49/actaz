//! The production and the test address lists end to end (#457): the product's own filer, probe and transport
//! against two local TLS servers, with both lists switched on. Also what a court that refuses the client
//! certificate looks like, and how many probes may leave in one day.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use app::models::{FilingCredential, Firm, User};
use app::services::court_filing::credentials;
use app::services::court_filing::{
    CourtFilingRateLimiter, CourtInstance, DisabledCloudA3Signer, FakeClock, HomologationProbeInput,
    HomologationProbeOutcome, IcpBrasilA1CertificateProvider, LiveMniTransport, MAX_PROBES_PER_COURT_DAY,
    MAX_PROBES_PER_FIRM_COURT_DAY, MniAddressBook, MniEndpointEntry, MniEnvironment, MniHomologationEndpointEntry,
    MniTransport, MniTransportError, PJE_MNI_ENDPOINTS, PJE_MNI_HOMOLOGATION_ENDPOINTS, PjeMniCourtFiler,
    SubmitOutcome, run_homologation_probe_on, submit_filing,
};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::mni_local_tls::{SpawnedTlsServer, TlsServerAction, spawn_tls_server, valid_soap_body};
use super::{AutoFilingFixture, enroll_test_a1, prepare_confirmed_package, setup_fixture, test_ecpf_pfx};
use crate::common::certs::GeneratedPfx;

const COURT: &str = "5.02";

fn accepted(protocol: &str) -> TlsServerAction {
    let body = valid_soap_body(protocol);
    TlsServerAction::RawBytes(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/xml; charset=UTF-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_bytes(),
    )
}

/// Production and test server of the same court and instance, both switched on.
struct TwoCourts {
    production: SpawnedTlsServer,
    homologation: SpawnedTlsServer,
    book: MniAddressBook,
    ca_pem: Vec<u8>,
}

impl TwoCourts {
    async fn start(production_ca: &GeneratedPfx) -> Self {
        let ours = test_ecpf_pfx();
        let production = spawn_tls_server(production_ca, true, accepted("PROT-PRODUCTION-1")).await;
        let homologation = spawn_tls_server(ours, true, accepted("PROT-TEST-1")).await;
        let book = MniAddressBook::for_loopback_test(
            Box::leak(Box::new([MniEndpointEntry {
                court_code: COURT,
                court_name: "Local",
                instance: CourtInstance::First,
                url: Box::leak(production.endpoint.clone().into_boxed_str()),
                verified: true,
                homologated: true,
            }])),
            Box::leak(Box::new([MniHomologationEndpointEntry {
                court_code: COURT,
                court_name: "Local (test)",
                instance: CourtInstance::First,
                url: Box::leak(homologation.endpoint.clone().into_boxed_str()),
                verified: true,
            }])),
        );
        Self {
            production,
            homologation,
            book,
            ca_pem: production_ca.ca_pem.clone().into_bytes(),
        }
    }

    fn transport(&self, environment: MniEnvironment) -> LiveMniTransport {
        let ca = match environment {
            MniEnvironment::Production => self.ca_pem.clone(),
            MniEnvironment::Homologation => test_ecpf_pfx().ca_pem.clone().into_bytes(),
        };
        LiveMniTransport::for_loopback_lists_test(environment, self.book, ca, Arc::new(IcpBrasilA1CertificateProvider))
    }

    fn filer(&self, user: &User, credential_id: i64, transport: LiveMniTransport) -> PjeMniCourtFiler {
        PjeMniCourtFiler::new(
            user.id,
            Some(credential_id),
            Arc::new(transport),
            Arc::new(DisabledCloudA3Signer),
            Arc::new(CourtFilingRateLimiter::new(20, 60_000, Arc::new(FakeClock::new(100)))),
        )
        .with_addresses(self.book)
    }

    async fn probe(
        &self,
        firm: &Firm,
        admin: &User,
        a1: &FilingCredential,
        transport: &dyn MniTransport,
    ) -> laravel::Result<HomologationProbeOutcome> {
        let input = HomologationProbeInput {
            court_code: COURT.to_owned(),
            instance: CourtInstance::First,
            credential_id: a1.id,
        };
        let provider = IcpBrasilA1CertificateProvider;
        run_homologation_probe_on(firm, admin, input, &self.book, &provider, transport).await
    }

    fn hits(&self) -> (usize, usize) {
        (
            self.production.hits.load(Ordering::SeqCst),
            self.homologation.hits.load(Ordering::SeqCst),
        )
    }
}

async fn fixture_with_custody() -> laravel::Result<(AutoFilingFixture, Firm)> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    Ok((fx, firm))
}

#[laravel::test]
async fn a_petition_and_a_probe_never_reach_the_address_of_the_other(_app: Application) -> laravel::Result<()> {
    let (fx, firm) = fixture_with_custody().await?;
    let lawyer_a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let admin_a1 = enroll_test_a1(&firm, &fx.admin).await?;
    let courts = TwoCourts::start(test_ecpf_pfx()).await;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Two lists").await?;

    // Crossed on purpose: each side asks its own list and gets a transport of the other environment.
    let wrong = courts.filer(&fx.lawyer, lawyer_a1.id, courts.transport(MniEnvironment::Homologation));
    let outcome = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &wrong).await?;
    let SubmitOutcome::Failed {
        package, error_code, ..
    } = outcome
    else {
        panic!("a real petition must not leave through the test transport");
    };
    assert_eq!(error_code, "unverified_homologation_endpoint");
    let production = courts.transport(MniEnvironment::Production);
    let refused = courts.probe(&firm, &fx.admin, &admin_a1, &production).await?;
    assert_eq!(refused.error_code.as_deref(), Some("unverified_court_endpoint"));
    assert_eq!(courts.hits(), (0, 0), "a refusal opens no connection");

    let probe = courts.transport(MniEnvironment::Homologation);
    let answer = courts.probe(&firm, &fx.admin, &admin_a1, &probe).await?;
    assert_eq!(answer.protocol_number.as_deref(), Some("PROT-TEST-1"));
    assert_eq!(courts.hits(), (0, 1));

    let right = courts.filer(&fx.lawyer, lawyer_a1.id, courts.transport(MniEnvironment::Production));
    let outcome = submit_filing(&package, &fx.legal_case, &fx.lawyer, package.revision, None, &right).await?;
    let SubmitOutcome::Filed { package, .. } = outcome else {
        panic!("the petition reaches the production server");
    };
    assert_eq!(package.protocol_number_text().as_deref(), Some("PROT-PRODUCTION-1"));
    assert_eq!(courts.hits(), (1, 1));
    Ok(())
}

#[laravel::test]
async fn every_court_that_ships_with_the_product_is_off(_app: Application) -> laravel::Result<()> {
    let live = MniAddressBook::LIVE;
    assert!(!live.homologation_enabled());
    for entry in PJE_MNI_ENDPOINTS {
        assert!(!entry.is_enabled(), "{}", entry.court_name);
        assert!(live.production_url(entry.court_code, entry.instance).is_err());
    }
    for entry in PJE_MNI_HOMOLOGATION_ENDPOINTS {
        assert!(!entry.is_enabled(), "{}", entry.court_name);
        assert!(live.homologation_url(entry.court_code, entry.instance).is_none());
    }
    Ok(())
}

/// The helper in `common` gives every certificate the same authority, so another one is made here.
fn another_authority() -> Vec<u8> {
    let key = rcgen::KeyPair::generate().expect("a new key");
    let mut params = rcgen::CertificateParams::new(Vec::new()).expect("empty names");
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    params.self_signed(&key).expect("self signed").der().to_vec()
}

/// Under TLS 1.3 the client may finish its side and send the petition before it hears that its certificate was
/// refused. The product cannot tell, so it must not say that nothing was sent.
#[laravel::test]
async fn a_court_that_refuses_the_certificate_is_never_nothing_was_sent(_app: Application) -> laravel::Result<()> {
    let (fx, firm) = fixture_with_custody().await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    // This court trusts another certificate authority, so it does not accept ours.
    let mut stranger = super::generate_test_ecpf();
    stranger.ca_der = another_authority();
    let courts = TwoCourts::start(&stranger).await;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Refused certificate").await?;
    let filer = courts.filer(&fx.lawyer, a1.id, courts.transport(MniEnvironment::Production));
    let outcome = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?;
    assert_eq!(courts.hits().0, 0, "the court refused the handshake");
    let SubmitOutcome::HandoffRequired {
        package, error_code, ..
    } = outcome
    else {
        panic!("the lawyer must check the court");
    };
    assert_eq!(error_code, "connection_lost_after_submit");
    assert!(package.handoff_requires_court_check);
    Ok(())
}

async fn spend_probes(firm_id: i64, count: i64, age: &str) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO certificate_usage_logs (firm_id, action, outcome, court_code, created_at)
         SELECT {firm_id}, 'homologation_test', 'ok', {COURT}, NOW() - {age}::interval
         FROM generate_series(1, {count})"
    )
    .insert()
    .await?;
    Ok(())
}

#[laravel::test]
async fn probes_have_a_daily_limit_per_firm_and_per_court(_app: Application) -> laravel::Result<()> {
    let (fx, firm) = fixture_with_custody().await?;
    let a1 = enroll_test_a1(&firm, &fx.admin).await?;
    let courts = TwoCourts::start(test_ecpf_pfx()).await;
    let transport = courts.transport(MniEnvironment::Homologation);

    spend_probes(firm.id, MAX_PROBES_PER_FIRM_COURT_DAY, "25 hours").await?;
    spend_probes(firm.id, MAX_PROBES_PER_FIRM_COURT_DAY - 1, "0 seconds").await?;
    let last = courts.probe(&firm, &fx.admin, &a1, &transport).await?;
    assert!(
        last.accepted,
        "yesterday does not count and one place was left: {last:?}"
    );
    let refused = courts
        .probe(&firm, &fx.admin, &a1, &transport)
        .await
        .expect_err("spent");
    assert!(
        format!("{refused:?}").contains("O escritório já fez 10 testes"),
        "{refused:?}"
    );

    let other_firm = create!(Firm::factory() {}).await?;
    let left = MAX_PROBES_PER_COURT_DAY - MAX_PROBES_PER_FIRM_COURT_DAY;
    spend_probes(other_firm.id, left, "0 seconds").await?;
    let own = db::query!(
        "SELECT COUNT(*) FROM certificate_usage_logs
         WHERE firm_id = {firm.id} AND credential_id = {a1.id} AND action = 'homologation_test'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(own, Some(1), "the refused probe is not in the log of used certificates");
    assert_eq!(courts.hits(), (0, 1));
    Ok(())
}

#[laravel::test]
async fn one_firm_is_refused_when_the_others_spent_the_limit_of_the_court(_app: Application) -> laravel::Result<()> {
    let (fx, firm) = fixture_with_custody().await?;
    let a1 = enroll_test_a1(&firm, &fx.admin).await?;
    let other_firm = create!(Firm::factory() {}).await?;
    spend_probes(other_firm.id, MAX_PROBES_PER_COURT_DAY, "0 seconds").await?;
    let courts = TwoCourts::start(test_ecpf_pfx()).await;
    let transport = courts.transport(MniEnvironment::Homologation);
    let refused = courts
        .probe(&firm, &fx.admin, &a1, &transport)
        .await
        .expect_err("spent");
    assert!(
        format!("{refused:?}").contains("limite diário de testes deste tribunal"),
        "{refused:?}"
    );
    assert_eq!(courts.hits(), (0, 0));
    Ok(())
}

/// A transport of one environment refuses the address of the other even when it is handed over directly.
#[laravel::test]
async fn each_transport_refuses_the_other_list(_app: Application) -> laravel::Result<()> {
    let courts = TwoCourts::start(test_ecpf_pfx()).await;
    for (environment, url, code) in [
        (
            MniEnvironment::Production,
            &courts.homologation.endpoint,
            "unverified_court_endpoint",
        ),
        (
            MniEnvironment::Homologation,
            &courts.production.endpoint,
            "unverified_homologation_endpoint",
        ),
    ] {
        let soap = credentials::SecretBytes::from_string("<soap/>".to_owned());
        let err = courts
            .transport(environment)
            .send_manifestacao(url, &soap, super::homologation_isolation::sample_auth())
            .await
            .expect_err("the other list");
        assert_eq!(err, MniTransportError::PreSend { code, retryable: false });
    }
    assert_eq!(courts.hits(), (0, 0));
    Ok(())
}
