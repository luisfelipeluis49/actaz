//! The moment the request leaves (#457): before it every delay and every withdrawal is "nothing was sent",
//! after it silence is "check the court".

use std::sync::Arc;
use std::time::Duration;

use app::models::{FilingCredential, FilingPackage, User};
use app::services::court_filing::credentials::{self, SecretBytes};
use app::services::court_filing::{
    BoxFuture, CourtFilingRateLimiter, DisabledCloudA3Signer, FakeClock, FakeMniCertificateProvider, FakeMniTransport,
    MniClientAuth, MniResponse, MniTransport, MniTransportError, PjeMniCourtFiler, PreparedMniSend, SubmitLimits,
    SubmitOutcome, recover_stale_submitting_packages, submit_filing_with_limits,
};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::{
    AutoFilingFixture, enroll_test_a1, fixture_with_new_case, minimal_pdf, prepare_confirmed_package, setup_fixture,
};

#[derive(Clone, Copy, Debug)]
enum WhileOpening {
    RevokeCertificate,
    WithdrawOptIn,
    SweepPackage,
    Wait(Duration),
}

/// Something happens while the certificate is being opened for the connection. Its court counts what arrives.
struct SlowOpening {
    event: WhileOpening,
    credential: FilingCredential,
    actor: User,
    court: FakeMniTransport,
    court_silence: Duration,
}

impl SlowOpening {
    async fn happen(&self) -> laravel::Result<()> {
        let firm_id = self.credential.firm_id;
        match self.event {
            WhileOpening::RevokeCertificate => {
                credentials::revoke_and_purge(firm_id, self.credential.id, &self.actor).await?;
            }
            WhileOpening::WithdrawOptIn => {
                db::query!("UPDATE firms SET court_filing_a1_custody_enabled = FALSE WHERE id = {firm_id}")
                    .update()
                    .await?;
            }
            WhileOpening::SweepPackage => {
                recover_stale_submitting_packages(laravel::now().timestamp() + 10.minutes()).await?;
            }
            WhileOpening::Wait(delay) => tokio::time::sleep(delay).await,
        }
        Ok(())
    }
}

impl MniTransport for SlowOpening {
    fn prepare<'a>(
        &'a self,
        endpoint: &'a str,
        client_auth: MniClientAuth,
    ) -> BoxFuture<'a, Result<Box<dyn PreparedMniSend + 'a>, MniTransportError>> {
        Box::pin(async move {
            self.happen().await.expect("the event of the test");
            let court = self.court.prepare(endpoint, client_auth).await?;
            Ok(Box::new(SilentCourt {
                court,
                silence: self.court_silence,
            }) as Box<dyn PreparedMniSend + 'a>)
        })
    }
}

struct SilentCourt<'t> {
    court: Box<dyn PreparedMniSend + 't>,
    silence: Duration,
}

impl PreparedMniSend for SilentCourt<'_> {
    fn send<'a>(self: Box<Self>, soap: &'a SecretBytes) -> BoxFuture<'a, Result<MniResponse, MniTransportError>>
    where
        Self: 'a,
    {
        Box::pin(async move {
            let answer = self.court.send(soap).await;
            tokio::time::sleep(self.silence).await;
            answer
        })
    }
}

async fn send_while(
    fx: &AutoFilingFixture,
    pkg: &FilingPackage,
    credential: FilingCredential,
    event: WhileOpening,
    court_silence: Duration,
) -> laravel::Result<(SubmitOutcome, usize)> {
    let credential_id = credential.id;
    let transport = Arc::new(SlowOpening {
        event,
        credential,
        actor: fx.lawyer.clone(),
        court: FakeMniTransport::accept(MniResponse {
            protocol_number: "PROT-LEFT-1".to_owned(),
            filed_at: laravel::now().timestamp(),
            receipt_pdf: minimal_pdf(),
            external_reference: None,
            evidence_screenshots: Vec::new(),
        }),
        court_silence,
    });
    let filer = PjeMniCourtFiler::new(
        fx.lawyer.id,
        Some(credential_id),
        transport.clone(),
        Arc::new(DisabledCloudA3Signer),
        Arc::new(CourtFilingRateLimiter::new(20, 60_000, Arc::new(FakeClock::new(100)))),
    )
    .with_cert_provider(Arc::new(FakeMniCertificateProvider::default()))
    .with_test_endpoint("https://mock-pje.example.test/pje/intercomunicacao");
    let limits = SubmitLimits {
        preparation: Duration::from_millis(1_500),
        answer: Duration::from_millis(400),
        ..SubmitLimits::default()
    };
    let outcome =
        submit_filing_with_limits(pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer, limits).await?;
    Ok((outcome, transport.court.recorded_calls().len()))
}

#[laravel::test]
async fn what_happens_while_the_certificate_opens_stops_the_send(_app: Application) -> laravel::Result<()> {
    let first = setup_fixture(false).await?;
    for (event, expected_code, expected_status) in [
        (
            WhileOpening::RevokeCertificate,
            "missing_active_credential",
            "confirmed",
        ),
        (WhileOpening::WithdrawOptIn, "firm_a1_custody_disabled", "confirmed"),
        // The sweep already asked the lawyer to check the court, and that stays as it is.
        (WhileOpening::SweepPackage, "claim_lost_before_send", "handoff_required"),
        (
            WhileOpening::Wait(Duration::from_secs(30)),
            "preparation_timeout",
            "confirmed",
        ),
    ] {
        let fx = fixture_with_new_case(&first, false).await?;
        let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
        let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
        let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Stopped before leaving").await?;
        let (outcome, arrived) = send_while(&fx, &pkg, a1, event, Duration::ZERO).await?;
        let SubmitOutcome::Failed {
            package, error_code, ..
        } = outcome
        else {
            panic!("{event:?}: nothing was sent, so this is a plain failure");
        };
        assert_eq!(
            (error_code.as_str(), package.status.as_str()),
            (expected_code, expected_status)
        );
        assert_eq!(arrived, 0, "{event:?}: nothing may reach the court");
    }
    Ok(())
}

/// The wait before the departure is longer than the limit for the answer, and it must not use any of it.
#[laravel::test]
async fn the_limit_for_the_answer_starts_when_the_request_leaves(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let queue = WhileOpening::Wait(Duration::from_millis(600));
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Waited for the reader").await?;
    let (outcome, arrived) = send_while(&fx, &pkg, a1.clone(), queue, Duration::ZERO).await?;
    assert!(
        matches!(outcome, SubmitOutcome::Filed { .. }),
        "the wait is not the court's time"
    );
    assert_eq!(arrived, 1);

    let fx = fixture_with_new_case(&fx, false).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Silent court").await?;
    let (outcome, arrived) = send_while(&fx, &pkg, a1, queue, Duration::from_secs(30)).await?;
    let SubmitOutcome::HandoffRequired { error_code, .. } = outcome else {
        panic!("the petition left, so the lawyer must check the court");
    };
    assert_eq!((error_code.as_str(), arrived), ("submit_timeout", 1));
    Ok(())
}
