use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use app::models::FilingPackage;
use app::services::court_filing::{
    AttachDocumentInput, BoxFuture, CourtFiler, CourtFilerError, CourtFilingRateLimiter, CreatePackageInput,
    DisabledCloudA3Signer, FakeClock, FakeMniTransport, FilingRequest, FilingSubmissionResult, ManualCourtFiler,
    ManualReceiptInput, MniResponse, PJE_MNI_CHANNEL, PjeMniCourtFiler, SubmitOutcome, attach_document, cancel_package,
    confirm_package, create_package, credentials, record_handoff_court_check, run_preflight, submit_filing,
};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{
    AutoFilingFixture, enroll_test_a1, fixture_with_new_case, minimal_pdf, prepare_confirmed_package, setup_fixture,
};

const MOCK_MNI_URL: &str = "https://mock-pje.example.test/pje/intercomunicacao";

struct BadReceiptFiler {
    protocol: &'static str,
}

impl CourtFiler for BadReceiptFiler {
    fn channel(&self) -> &'static str {
        PJE_MNI_CHANNEL
    }

    fn submit<'a>(
        &'a self,
        _request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        let protocol = self.protocol;
        Box::pin(async move {
            Ok(FilingSubmissionResult {
                protocol_number: protocol.to_string(),
                filed_at: laravel::now().timestamp(),
                receipt_bytes: b"not-a-pdf".to_vec(),
                receipt_mime: "application/pdf".to_string(),
                external_reference: None,
                evidence_screenshots: Vec::new(),
            })
        })
    }
}

struct SlowRaceFiler {
    calls: Arc<AtomicUsize>,
    protocol: &'static str,
}

impl CourtFiler for SlowRaceFiler {
    fn channel(&self) -> &'static str {
        PJE_MNI_CHANNEL
    }

    fn submit<'a>(
        &'a self,
        _request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        let calls = self.calls.clone();
        let protocol = self.protocol;
        Box::pin(async move {
            calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(80)).await;
            Ok(FilingSubmissionResult {
                protocol_number: protocol.to_string(),
                filed_at: laravel::now().timestamp(),
                receipt_bytes: minimal_pdf(),
                receipt_mime: "application/pdf".to_string(),
                external_reference: None,
                evidence_screenshots: Vec::new(),
            })
        })
    }
}

#[laravel::test]
async fn send_time_case_guard_blocks_confirmed_second_package_when_first_is_submitting_or_flagged(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let p1 = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote 1").await?;
    let p2 = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote 2").await?;
    let p3_ready = prepare_ready_package_on_case(&fx, "Pacote 3 Pronto").await?;
    let ok_transport = Arc::new(FakeMniTransport::accept(sample_response("MNI-NEVER-SENT")));
    let filer = mni_filer(fx.lawyer.id, a1.id, ok_transport.clone());

    db::query!("UPDATE filing_packages SET status = 'submitting' WHERE id = {p1.id}")
        .update()
        .await?;
    let err_confirm = confirm_package(&p3_ready, &fx.lawyer, p3_ready.revision, true, None)
        .await
        .unwrap_err();
    assert!(err_confirm.to_string().contains("outro pacote em protocolo"));
    assert_send_blocked(&fx, &p2, &filer, &ok_transport, "outro pacote em protocolo").await?;

    db::query!(
        "UPDATE filing_packages SET status = 'handoff_required', handoff_requires_court_check = TRUE WHERE id = {p1.id}"
    )
    .update()
    .await?;
    assert_send_blocked(&fx, &p2, &filer, &ok_transport, "envio inconclusivo").await
}

async fn assert_send_blocked(
    fx: &AutoFilingFixture,
    pkg: &FilingPackage,
    filer: &PjeMniCourtFiler,
    transport: &FakeMniTransport,
    expected_reason: &str,
) -> laravel::Result<()> {
    let err = submit_filing(pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, filer)
        .await
        .err()
        .expect("send must be blocked by case guard");
    assert!(
        err.to_string().contains(expected_reason),
        "expected reason '{expected_reason}', got: {err}"
    );
    assert_eq!(transport.recorded_calls().len(), 0);
    Ok(())
}

#[laravel::test]
async fn concurrent_sends_on_same_case_prove_case_lock_exactly_one_wins(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let p1 = prepare_confirmed_package(&fx, &fx.lawyer, "Race 1").await?;
    let p2 = prepare_confirmed_package(&fx, &fx.lawyer, "Race 2").await?;
    let calls = Arc::new(AtomicUsize::new(0));
    let f1 = SlowRaceFiler {
        calls: calls.clone(),
        protocol: "MNI-RACE-1",
    };
    let f2 = SlowRaceFiler {
        calls: calls.clone(),
        protocol: "MNI-RACE-2",
    };

    let (r1, r2) = tokio::join!(
        submit_filing(&p1, &fx.legal_case, &fx.lawyer, p1.revision, None, &f1),
        submit_filing(&p2, &fx.legal_case, &fx.lawyer, p2.revision, None, &f2),
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1, "exactly one send may enter filer");
    let (ok_count, err_msg) = match (r1, r2) {
        (Ok(SubmitOutcome::Filed { .. }), Err(e)) | (Err(e), Ok(SubmitOutcome::Filed { .. })) => (1, e.to_string()),
        _ => panic!("expected exactly one winner and one blocked loser"),
    };
    assert_eq!(ok_count, 1);
    assert!(err_msg.contains("outro pacote em protocolo"), "got: {err_msg}");
    Ok(())
}

#[laravel::test]
async fn cancel_refused_on_flagged_package_with_protocol_and_two_unconfirmed_flagged_packages_unblock(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let flagged = trigger_flagged_with_protocol(&fx, "MNI-LOCK-77").await?;
    assert!(cancel_package(&flagged, &fx.lawyer, flagged.revision).await.is_err());
    app.post(format!("/erp/juridico/peticionamento/{}/cancelar", flagged.id))
        .acting_as(&fx.lawyer)
        .json(json!({ "revision": flagged.revision }))
        .await
        .assert_status(422);

    // S4: two packages on the same case, both flagged with saved protocols and NO valid confirmation
    // (one cancelled, one draft), must both be recoverable via manual receipt without deadlocking.
    let fx_s4 = fixture_with_new_case(&fx, false).await?;
    let p1 = prepare_unconfirmed_flagged_protocol(&fx_s4, "Pacote S4 A", "cancelled", "MNI-S4-A").await?;
    let p2 = prepare_unconfirmed_flagged_protocol(&fx_s4, "Pacote S4 B", "draft", "MNI-S4-B").await?;
    let p3_ready = prepare_ready_package_on_case(&fx_s4, "Pacote S4 Livre").await?;
    assert!(
        confirm_package(&p3_ready, &fx_s4.lawyer, p3_ready.revision, true, None)
            .await
            .is_err()
    );
    assert!(
        record_handoff_court_check(&p1, &fx_s4.lawyer, p1.revision, true)
            .await
            .is_err()
    );
    assert!(
        record_handoff_court_check(&p2, &fx_s4.lawyer, p2.revision, true)
            .await
            .is_err()
    );

    finalize_manual_recovery(&fx_s4, &p1, "MNI-S4-A").await?;
    finalize_manual_recovery(&fx_s4, &p2, "MNI-S4-B").await?;
    let confirmed_p3 = confirm_package(&p3_ready, &fx_s4.lawyer, p3_ready.revision, true, None).await?;
    assert_eq!(confirmed_p3.status, "confirmed");
    Ok(())
}

async fn prepare_unconfirmed_flagged_protocol(
    fx: &AutoFilingFixture,
    title: &str,
    status: &str,
    protocol: &str,
) -> laravel::Result<FilingPackage> {
    let pkg = prepare_ready_package_on_case(fx, title).await?;
    let enc = laravel::crypt::encrypt_string(protocol)?;
    db::query!(
        "UPDATE filing_packages
         SET status = {status}, handoff_requires_court_check = TRUE,
             protocol_number_encrypted = {enc},
             confirmed_by_user_id = NULL, confirmed_at = NULL, confirmation_sha256 = NULL
         WHERE id = {pkg.id}"
    )
    .update()
    .await?;
    FilingPackage::find_or_fail(pkg.id).await
}

async fn trigger_flagged_with_protocol(
    fx: &AutoFilingFixture,
    protocol: &'static str,
) -> laravel::Result<FilingPackage> {
    let p1 = prepare_confirmed_package(fx, &fx.lawyer, "Pacote Protocolo Salvo").await?;
    let filer = BadReceiptFiler { protocol };
    let SubmitOutcome::HandoffRequired { package, .. } =
        submit_filing(&p1, &fx.legal_case, &fx.lawyer, p1.revision, None, &filer).await?
    else {
        panic!("expected HandoffRequired");
    };
    assert_eq!(package.protocol_number_text().as_deref(), Some(protocol));
    Ok(package)
}

async fn finalize_manual_recovery(fx: &AutoFilingFixture, pkg: &FilingPackage, protocol: &str) -> laravel::Result<()> {
    let manual = ManualReceiptInput {
        protocol_number: protocol.to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_bytes: minimal_pdf(),
    };
    let SubmitOutcome::Filed { package: recovered, .. } = submit_filing(
        pkg,
        &fx.legal_case,
        &fx.lawyer,
        pkg.revision,
        Some(manual),
        &ManualCourtFiler,
    )
    .await?
    else {
        panic!("expected manual receipt recovery to finalize flagged package");
    };
    assert_eq!(recovered.status, "filed");
    assert!(!recovered.handoff_requires_court_check);
    Ok(())
}

fn mni_filer(user_id: i64, cred_id: i64, transport: Arc<FakeMniTransport>) -> PjeMniCourtFiler {
    PjeMniCourtFiler::new(
        user_id,
        Some(cred_id),
        transport,
        Arc::new(DisabledCloudA3Signer),
        Arc::new(CourtFilingRateLimiter::new(20, 60_000, Arc::new(FakeClock::new(100)))),
    )
    .with_test_endpoint(MOCK_MNI_URL)
}

fn sample_response(protocol: &str) -> MniResponse {
    MniResponse {
        protocol_number: protocol.to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_pdf: minimal_pdf(),
        external_reference: None,
        evidence_screenshots: Vec::new(),
    }
}

pub(super) async fn prepare_ready_package_on_case(
    fx: &AutoFilingFixture,
    title: &str,
) -> laravel::Result<FilingPackage> {
    let doc = store_petition_doc(fx).await?;
    let pkg = create_package(
        &fx.legal_case,
        &fx.lawyer,
        CreatePackageInput {
            title: title.to_string(),
            cnj_number: None,
            petition_kind: "manifestacao".to_string(),
            deadline_id: None,
            classe_processual: None,
            assunto_processual: None,
            notes: None,
            double_check_required: false,
        },
    )
    .await?;
    attach_document(
        &pkg,
        &fx.legal_case,
        &fx.lawyer,
        AttachDocumentInput {
            vault_document_id: doc.id,
            role: "petition".to_string(),
            label: None,
        },
    )
    .await?;
    run_preflight(&pkg, &fx.lawyer).await
}

async fn store_petition_doc(fx: &AutoFilingFixture) -> laravel::Result<app::models::VaultDocument> {
    Box::pin(app::services::vault::store_bytes(
        fx.firm.id,
        app::services::vault::NewDocument {
            title: "Petição",
            kind: "petition",
            legal_case_id: Some(fx.legal_case.id),
            contact_id: None,
            uploaded_by_id: Some(fx.lawyer.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: false,
        },
        minimal_pdf(),
    ))
    .await
}
