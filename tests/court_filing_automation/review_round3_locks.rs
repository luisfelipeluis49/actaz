use std::sync::Arc;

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

use super::{AutoFilingFixture, enroll_test_a1, minimal_pdf, prepare_confirmed_package, setup_fixture};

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
    assert!(
        confirm_package(&p3_ready, &fx.lawyer, p3_ready.revision, true, None)
            .await
            .is_err()
    );
    assert_send_blocked(&fx, &p2, &filer, &ok_transport).await?;

    db::query!(
        "UPDATE filing_packages SET status = 'handoff_required', handoff_requires_court_check = TRUE WHERE id = {p1.id}"
    )
    .update()
    .await?;
    assert_send_blocked(&fx, &p2, &filer, &ok_transport).await
}

async fn assert_send_blocked(
    fx: &AutoFilingFixture,
    pkg: &FilingPackage,
    filer: &PjeMniCourtFiler,
    transport: &FakeMniTransport,
) -> laravel::Result<()> {
    assert!(
        submit_filing(pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, filer)
            .await
            .is_err()
    );
    assert_eq!(transport.recorded_calls().len(), 0);
    Ok(())
}

#[laravel::test]
async fn concurrent_confirmations_serialize_under_case_lock_without_deadlock(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let r1 = prepare_ready_package_on_case(&fx, "Concorrente 1").await?;
    let r2 = prepare_ready_package_on_case(&fx, "Concorrente 2").await?;

    let (res1, res2) = tokio::join!(
        confirm_package(&r1, &fx.lawyer, r1.revision, true, None),
        confirm_package(&r2, &fx.lawyer, r2.revision, true, None),
    );
    let (c1, c2) = (res1?, res2?);
    assert_eq!((c1.status.as_str(), c2.status.as_str()), ("confirmed", "confirmed"));

    db::query!(
        "UPDATE filing_packages SET status = 'handoff_required', handoff_requires_court_check = TRUE WHERE id = {c1.id}"
    )
    .update()
    .await?;
    let r3 = prepare_ready_package_on_case(&fx, "Concorrente 3").await?;
    let r4 = prepare_ready_package_on_case(&fx, "Concorrente 4").await?;
    let (res3, res4) = tokio::join!(
        confirm_package(&r3, &fx.lawyer, r3.revision, true, None),
        confirm_package(&r4, &fx.lawyer, r4.revision, true, None),
    );
    assert!(res3.is_err() && res4.is_err());
    Ok(())
}

#[laravel::test]
async fn cancel_refused_on_flagged_package_with_protocol_and_legacy_cancelled_recovery_unblocks_case(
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

    db::query!("UPDATE filing_packages SET status = 'cancelled' WHERE id = {flagged.id}")
        .update()
        .await?;
    let legacy = FilingPackage::find_or_fail(flagged.id).await?;
    let p2_ready = prepare_ready_package_on_case(&fx, "Pacote Novo Desbloqueado").await?;
    assert!(
        confirm_package(&p2_ready, &fx.lawyer, p2_ready.revision, true, None)
            .await
            .is_err()
    );
    assert!(
        record_handoff_court_check(&legacy, &fx.lawyer, legacy.revision, true)
            .await
            .is_err()
    );
    assert_legacy_manual_recovery_unblocks(&fx, &legacy, &p2_ready, "MNI-LOCK-77").await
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

async fn assert_legacy_manual_recovery_unblocks(
    fx: &AutoFilingFixture,
    legacy: &FilingPackage,
    p2_ready: &FilingPackage,
    protocol: &str,
) -> laravel::Result<()> {
    let manual = ManualReceiptInput {
        protocol_number: protocol.to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_bytes: minimal_pdf(),
    };
    let SubmitOutcome::Filed { package: recovered, .. } = submit_filing(
        legacy,
        &fx.legal_case,
        &fx.lawyer,
        legacy.revision,
        Some(manual),
        &ManualCourtFiler,
    )
    .await?
    else {
        panic!("expected manual receipt recovery to finalize legacy cancelled row");
    };
    assert_eq!(recovered.status, "filed");
    assert!(!recovered.handoff_requires_court_check);
    let confirmed_p2 = confirm_package(p2_ready, &fx.lawyer, p2_ready.revision, true, None).await?;
    assert_eq!(confirmed_p2.status, "confirmed");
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
