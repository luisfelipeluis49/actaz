//! Findings of the second review of #460: the number that could not be saved, a certificate revoked during a
//! send, and the rotation of the two columns added by #457.

use std::sync::Arc;

use app::models::{FilingAttempt, FilingCredential, FilingMemberCpf, User};
use app::services::court_filing::credentials::{self, SecretBytes};
use app::services::court_filing::{
    AutomatedFilerSource, BoxFuture, ChannelCapabilitySource, CourtFiler, CourtFilingRateLimiter,
    DisabledCloudA3Signer, FakeClock, FakeMniCertificateProvider, FakeMniTransport, MniCertificateProvider,
    MniTransportError, PjeMniCourtFiler, SignedA1Batch, SubmitOutcome, rotate_encrypted_fields, submit_filing,
};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db;
use laravel::http::client::reqwest;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::review_round2::AllMniReadyCaps;
use super::review_round4_workflow::DeletingRowFiler;
use super::vault_and_opt_in::{PREVIOUS_KEY, app_with_previous_key};
use super::{AutoFilingFixture, enroll_test_a1, prepare_confirmed_package, setup_fixture};

struct CourtThatLosesTheRow {
    package_id: i64,
}

impl AutomatedFilerSource for CourtThatLosesTheRow {
    fn pje_mni(&self, _actor_id: i64, _credential_id: i64) -> Arc<dyn CourtFiler> {
        Arc::new(DeletingRowFiler {
            package_id: self.package_id,
            protocol: "PROT-NOT-SAVED-7".to_owned(),
            entered: None,
            release: None,
            done: None,
        })
    }
}

async fn fixture_with_a1() -> laravel::Result<(AutoFilingFixture, FilingCredential)> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    Ok((fx, a1))
}

/// An error page would replace the text, so the number must arrive as a page of its own.
#[laravel::test]
async fn a_number_that_could_not_be_saved_reaches_the_browser(app: Application) -> laravel::Result<()> {
    let (fx, a1) = fixture_with_a1().await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Number not saved").await?;
    app.swap_as(Arc::new(AllMniReadyCaps) as Arc<dyn ChannelCapabilitySource>);
    app.swap_as(Arc::new(CourtThatLosesTheRow { package_id: pkg.id }) as Arc<dyn AutomatedFilerSource>);

    let response = app
        .post(format!("/erp/juridico/peticionamento/{}/protocolar-bot", pkg.id))
        .acting_as(&fx.lawyer)
        .header("X-Inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(&app).await)
        .json(json!({ "channel": "pje_mni", "credential_id": a1.id, "revision": pkg.revision }))
        .await;
    response.assert_ok();
    let page: Value = serde_json::from_str(&response.text())?;
    assert_eq!(page["component"], "Erp/Law/FilingPackages/AnswerNotSaved");
    assert_eq!(page["props"]["protocol_number"], "PROT-NOT-SAVED-7");
    assert_eq!(page["props"]["accepted"], true);
    assert_eq!(page["props"]["may_have_been_sent"], true);
    assert_eq!(page["props"]["package_id"], pkg.id);
    Ok(())
}

#[derive(Clone, Copy)]
enum Withdrawal {
    Certificate,
    OptIn,
}

/// Someone withdraws the certificate while the petition is being signed.
struct WithdrawnWhileSigning {
    what: Withdrawal,
    credential: FilingCredential,
    actor: User,
}

impl WithdrawnWhileSigning {
    async fn withdraw(&self) -> laravel::Result<()> {
        let firm_id = self.credential.firm_id;
        match self.what {
            Withdrawal::Certificate => {
                credentials::revoke_and_purge(firm_id, self.credential.id, &self.actor).await?;
            }
            Withdrawal::OptIn => {
                db::query!("UPDATE firms SET court_filing_a1_custody_enabled = FALSE WHERE id = {firm_id}")
                    .update()
                    .await?;
            }
        }
        Ok(())
    }
}

impl MniCertificateProvider for WithdrawnWhileSigning {
    fn prepare_mtls_identity<'a>(
        &'a self,
        _pfx: &'a SecretBytes,
        _pin: &'a SecretBytes,
    ) -> BoxFuture<'a, Result<Option<reqwest::Identity>, &'static str>> {
        Box::pin(async { Ok(None) })
    }

    fn sign_documents<'a>(
        &'a self,
        pfx: &'a SecretBytes,
        pin: &'a SecretBytes,
        documents: &'a [&'a [u8]],
        signed_at_mni: &'a str,
    ) -> BoxFuture<'a, Result<SignedA1Batch, &'static str>> {
        Box::pin(async move {
            self.withdraw().await.map_err(|_| "withdrawal_failed")?;
            FakeMniCertificateProvider::default()
                .sign_documents(pfx, pin, documents, signed_at_mni)
                .await
        })
    }
}

#[laravel::test]
async fn a_certificate_withdrawn_during_the_send_stops_it(_app: Application) -> laravel::Result<()> {
    for (what, expected) in [
        (Withdrawal::Certificate, "missing_active_credential"),
        (Withdrawal::OptIn, "firm_a1_custody_disabled"),
    ] {
        let (fx, a1) = fixture_with_a1().await?;
        let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Withdrawn during the send").await?;
        // Would end as "check the court" if the petition ever reached it.
        let court = Arc::new(FakeMniTransport::fail(MniTransportError::TimeoutAfterSubmit));
        let filer = PjeMniCourtFiler::new(
            fx.lawyer.id,
            Some(a1.id),
            court.clone(),
            Arc::new(DisabledCloudA3Signer),
            Arc::new(CourtFilingRateLimiter::new(20, 60_000, Arc::new(FakeClock::new(100)))),
        )
        .with_cert_provider(Arc::new(WithdrawnWhileSigning {
            what,
            credential: a1,
            actor: fx.lawyer.clone(),
        }))
        .with_test_endpoint("https://mock-pje.example.test/pje/intercomunicacao");
        let outcome = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?;
        let SubmitOutcome::Failed {
            package, error_code, ..
        } = outcome
        else {
            panic!("nothing was sent, so this is not a handoff");
        };
        assert_eq!((error_code.as_str(), package.status.as_str()), (expected, "confirmed"));
        assert!(court.recorded_calls().is_empty());
    }
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn the_second_number_and_the_discard_reason_are_rotated(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Rotation").await?;
    let old_key = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let second = old_key.encrypt_string("PROT-SECOND-1")?;
    let reason = old_key.encrypt_string("Conferido no portal.")?;
    db::query!(
        "UPDATE filing_packages SET secondary_protocol_encrypted = {second}, court_check_reason_encrypted = {reason}
         WHERE id = {pkg.id}"
    )
    .update()
    .await?;
    rotate_encrypted_fields().await?;
    let (second, reason) = db::query!(
        "SELECT secondary_protocol_encrypted, court_check_reason_encrypted FROM filing_packages WHERE id = {pkg.id}"
    )
    .select_one_as::<(Encrypted<String>, Encrypted<String>)>()
    .await?
    .expect("package");
    assert!(!second.uses_previous_key() && !reason.uses_previous_key());
    assert_eq!(second.as_str(), "PROT-SECOND-1");
    assert_eq!(reason.as_str(), "Conferido no portal.");
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn the_numbers_of_an_attempt_and_the_cpf_of_a_member_are_rotated(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Rotation of attempts").await?;
    let old_key = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let (first, second) = (old_key.encrypt_string("PROT-A-1")?, old_key.encrypt_string("PROT-A-2")?);
    let cpf = old_key.encrypt_string("52998224725")?;
    db::query!(
        "INSERT INTO filing_attempts (firm_id, filing_package_id, filer_channel, status,
                                      protocol_number_encrypted, secondary_protocol_encrypted)
         VALUES ({pkg.firm_id}, {pkg.id}, 'pje_mni', 'handoff_required', {first}, {second})"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO filing_member_cpfs (firm_id, user_id, cpf, cpf_hint)
         VALUES ({pkg.firm_id}, {fx.lawyer.id}, {cpf}, '25')"
    )
    .insert()
    .await?;
    assert_eq!(rotate_encrypted_fields().await?, 2);
    assert_eq!(rotate_encrypted_fields().await?, 0, "nothing is left under the old key");
    let attempt = FilingAttempt::query()
        .filter(FilingAttempt::filing_package_id.eq(pkg.id))
        .first_or_fail()
        .await?;
    assert_eq!(attempt.court_numbers(), ["PROT-A-1", "PROT-A-2"]);
    let recorded = FilingMemberCpf::for_member(pkg.firm_id, fx.lawyer.id)
        .await?
        .expect("CPF");
    assert!(!recorded.cpf.uses_previous_key());
    assert_eq!(recorded.cpf.as_str(), "52998224725");
    Ok(())
}
