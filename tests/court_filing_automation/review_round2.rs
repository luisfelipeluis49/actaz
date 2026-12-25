use std::sync::Arc;
use std::time::Duration;

use app::models::deadline_workflow::WorkflowStatus;
use app::models::{Deadline, FilingAttempt, FilingPackage, Firm};
use app::services::court_filing::{
    BoxFuture, ChannelCapabilities, ChannelCapabilitySource, CourtFiler, CourtFilerError, CourtFilingRateLimiter,
    CreatePackageInput, DisabledCloudA3Signer, FakeClock, FakeMniCertificateProvider, FakeMniTransport, FilingRequest,
    FilingSubmissionResult, MniTransportError, PJE_MNI_CHANNEL, PjeMniCourtFiler, SubmitOutcome, attach_document,
    cancel_package, confirm_package, create_package, credentials, recover_stale_submitting_packages, run_preflight,
    submit_filing, submit_filing_with_timeout,
};
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, civil};
use serde_json::json;

use super::{
    AutoFilingFixture, enroll_test_a1, enroll_test_cloud_a3, minimal_pdf, prepare_confirmed_package, setup_fixture,
};

#[path = "../../database/migrations/2026_12_22_005001_add_handoff_court_check_to_filing_packages.rs"]
mod handoff_court_check_migration;

const MOCK_MNI_URL: &str = "https://mock-pje.example.test/pje/intercomunicacao";

struct HangingFiler;

impl CourtFiler for HangingFiler {
    fn channel(&self) -> &'static str {
        PJE_MNI_CHANNEL
    }

    fn submit<'a>(
        &'a self,
        _request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        Box::pin(async {
            tokio::time::sleep(Duration::from_millis(250)).await;
            Ok(FilingSubmissionResult {
                protocol_number: "LATE-UNUSED".to_string(),
                filed_at: laravel::now().timestamp(),
                receipt_bytes: minimal_pdf(),
                receipt_mime: "application/pdf".to_string(),
                external_reference: None,
                evidence_screenshots: Vec::new(),
            })
        })
    }
}

struct SweptWhileInFlightFiler {
    protocol: &'static str,
}

impl CourtFiler for SweptWhileInFlightFiler {
    fn channel(&self) -> &'static str {
        PJE_MNI_CHANNEL
    }

    fn submit<'a>(
        &'a self,
        _request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        let protocol = self.protocol;
        Box::pin(async move {
            let future_cutoff = laravel::now().timestamp() + 10.minutes();
            let recovered = recover_stale_submitting_packages(future_cutoff)
                .await
                .map_err(|_| CourtFilerError::handoff("sweep_failed"))?;
            assert!(recovered >= 1);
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

pub(super) struct AllMniReadyCaps;

impl ChannelCapabilitySource for AllMniReadyCaps {
    fn capabilities(&self, _court_code: &str, firm: &Firm) -> ChannelCapabilities {
        ChannelCapabilities {
            mni_switch_on: true,
            mni_implemented: true,
            mni_endpoint_verified: true,
            cloud_a3_available: false,
            browser_implemented: false,
            firm_a1_custody_enabled: firm.court_filing_a1_custody_enabled,
        }
    }
}

#[laravel::test]
async fn submit_timeout_hands_off_well_before_sweep(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Timeout Submit").await?;
    let out = submit_filing_with_timeout(
        &pkg,
        &fx.legal_case,
        &fx.lawyer,
        pkg.revision,
        None,
        &HangingFiler,
        Duration::from_millis(20),
    )
    .await?;
    assert!(matches!(
        out,
        SubmitOutcome::HandoffRequired { ref error_code, ref package, .. }
            if error_code == "submit_timeout" && package.handoff_requires_court_check
    ));
    Ok(())
}

#[laravel::test]
async fn late_reply_after_sweep_keeps_protocol_and_never_marks_deadline_filed(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let deadline = create_in_progress_deadline(fx.firm.id, fx.legal_case.id).await?;
    let pkg_late = prepare_confirmed_deadline_package(&fx, deadline.id).await?;
    let late_filer = SweptWhileInFlightFiler {
        protocol: "MNI-LATE-44",
    };
    let SubmitOutcome::HandoffRequired {
        package: late_pkg,
        error_code,
        ..
    } = submit_filing(
        &pkg_late,
        &fx.legal_case,
        &fx.lawyer,
        pkg_late.revision,
        None,
        &late_filer,
    )
    .await?
    else {
        panic!("expected HandoffRequired(late_reply_after_sweep)");
    };
    assert_eq!(error_code, "late_reply_after_sweep");
    assert_eq!(late_pkg.protocol_number_text().as_deref(), Some("MNI-LATE-44"));
    assert!(
        late_pkg.filing_proof_id.is_none(),
        "late reply must never create a deadline filing_proof"
    );
    assert!(late_pkg.receipt_vault_document_id.is_some());
    assert_eq!(
        Deadline::find_or_fail(deadline.id).await?.workflow(),
        WorkflowStatus::InProgress
    );
    Ok(())
}

#[laravel::test]
async fn cancelling_flagged_package_blocks_new_package_confirmation_until_court_check(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;

    let flagged = trigger_handoff_and_cancel(&fx, a1.id).await?;
    let pkg2 = prepare_ready_package_on_case(&fx, "Pacote Novo Mesmo Processo").await?;
    assert!(
        confirm_package(&pkg2, &fx.lawyer, pkg2.revision, true, None)
            .await
            .is_err(),
        "confirming a new package on a case with an unresolved cancelled handoff must fail"
    );

    let show = app
        .get(format!("/erp/juridico/peticionamento/{}", pkg2.id))
        .acting_as(&fx.lawyer)
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(&app).await)
        .await;
    assert_blocking_package_in_show(&show, flagged.id)?;

    app.post(format!(
        "/erp/juridico/peticionamento/{}/confirmar-conferencia-tribunal",
        flagged.id
    ))
    .acting_as(&fx.lawyer)
    .json(json!({ "revision": flagged.revision, "confirmed_absent": true }))
    .await
    .assert_status(302);

    let confirmed2 = confirm_package(&pkg2, &fx.lawyer, pkg2.revision, true, None).await?;
    assert_eq!(confirmed2.status, "confirmed");
    Ok(())
}

fn assert_blocking_package_in_show(resp: &TestResponse, expected_id: i64) -> laravel::Result<()> {
    resp.assert_status(200);
    let body: serde_json::Value = serde_json::from_str(&resp.text())?;
    assert_eq!(
        body["props"]["package"]["case_unresolved_handoff"]["package_id"],
        json!(expected_id)
    );
    Ok(())
}

#[laravel::test]
async fn migration_backfills_unresolved_handoff_flag_for_pre_migration_rows(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let p_confirmed = prepare_confirmed_package(&fx, &fx.lawyer, "Antigo Confirmado").await?;
    let p_cancelled = prepare_confirmed_package(&fx, &fx.lawyer, "Antigo Cancelado").await?;
    let p_filed = prepare_confirmed_package(&fx, &fx.lawyer, "Antigo Protocolado").await?;
    let p_clean = prepare_confirmed_package(&fx, &fx.lawyer, "Antigo Limpo").await?;

    seed_pre_migration_attempts(&fx, p_confirmed.id, p_cancelled.id, p_filed.id).await?;
    rerun_handoff_migration_on_legacy_columns().await?;

    assert!(
        FilingPackage::find_or_fail(p_confirmed.id)
            .await?
            .handoff_requires_court_check
    );
    assert!(
        FilingPackage::find_or_fail(p_cancelled.id)
            .await?
            .handoff_requires_court_check
    );
    assert!(
        !FilingPackage::find_or_fail(p_filed.id)
            .await?
            .handoff_requires_court_check
    );
    assert!(
        !FilingPackage::find_or_fail(p_clean.id)
            .await?
            .handoff_requires_court_check
    );
    Ok(())
}

async fn rerun_handoff_migration_on_legacy_columns() -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("DROP INDEX IF EXISTS filing_packages_submitting_idx")
            .statement()
            .await?;
        tx.query(
            "ALTER TABLE filing_packages
                DROP COLUMN handoff_requires_court_check,
                DROP COLUMN court_checked_by_user_id,
                DROP COLUMN court_checked_at",
        )
        .statement()
        .await?;
        handoff_court_check_migration::migrate(tx).await
    })
    .await
}

#[laravel::test]
async fn http_bot_endpoint_reaches_credential_gate_with_injected_capabilities(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let _a1_lawyer = enroll_test_a1(&firm, &fx.lawyer).await?;
    let a3_lawyer = enroll_test_cloud_a3(firm.id, &fx.lawyer).await?;
    let a1_admin = enroll_test_a1(&firm, &fx.admin).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Gate Credencial HTTP").await?;

    app.swap_as(Arc::new(AllMniReadyCaps) as Arc<dyn ChannelCapabilitySource>);
    let url = format!("/erp/juridico/peticionamento/{}/protocolar-bot", pkg.id);

    // Passes `ensure_channel_runnable` (A1 is runnable), then `ensure_credential_runnable` rejects Cloud A3!
    let a3_resp = app
        .post(&url)
        .acting_as(&fx.lawyer)
        .json(json!({ "channel": "pje_mni", "credential_id": a3_lawyer.id, "revision": pkg.revision }))
        .await;
    a3_resp.assert_status(422);
    assert!(a3_resp.text().contains("credential_id"));

    // Selecting another lawyer's active A1 credential is refused with 403 (Súmula 115 STJ).
    app.post(&url)
        .acting_as(&fx.lawyer)
        .json(json!({ "channel": "pje_mni", "credential_id": a1_admin.id, "revision": pkg.revision }))
        .await
        .assert_status(403);

    assert_eq!(FilingPackage::find_or_fail(pkg.id).await?.status, "confirmed");
    let attempts = FilingAttempt::query()
        .filter(FilingAttempt::filing_package_id.eq(pkg.id))
        .count()
        .await?;
    assert_eq!(attempts, 0);
    Ok(())
}

async fn trigger_handoff_and_cancel(fx: &AutoFilingFixture, cred_id: i64) -> laravel::Result<FilingPackage> {
    let pkg = prepare_confirmed_package(fx, &fx.lawyer, "Pacote Flag Cancelado").await?;
    let filer = PjeMniCourtFiler::new(
        fx.lawyer.id,
        Some(cred_id),
        Arc::new(FakeMniTransport::fail(MniTransportError::TimeoutAfterSubmit)),
        Arc::new(DisabledCloudA3Signer),
        Arc::new(CourtFilingRateLimiter::new(10, 60_000, Arc::new(FakeClock::new(10)))),
    )
    .with_cert_provider(Arc::new(FakeMniCertificateProvider::default()))
    .with_test_endpoint(MOCK_MNI_URL);
    let SubmitOutcome::HandoffRequired { package, .. } =
        submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?
    else {
        panic!("expected HandoffRequired");
    };
    cancel_package(&package, &fx.lawyer, package.revision).await
}

async fn prepare_ready_package_on_case(fx: &AutoFilingFixture, title: &str) -> laravel::Result<FilingPackage> {
    let doc = store_new_petition(fx).await?;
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
        app::services::court_filing::AttachDocumentInput {
            vault_document_id: doc.id,
            role: "petition".to_string(),
            label: None,
        },
    )
    .await?;
    run_preflight(&pkg, &fx.lawyer).await
}

async fn store_new_petition(fx: &AutoFilingFixture) -> laravel::Result<app::models::VaultDocument> {
    Box::pin(app::services::vault::store_bytes(
        fx.firm.id,
        app::services::vault::NewDocument {
            title: "Petição Nova",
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

async fn prepare_confirmed_deadline_package(
    fx: &AutoFilingFixture,
    deadline_id: i64,
) -> laravel::Result<FilingPackage> {
    let pkg = prepare_ready_package_on_case(fx, "Pacote Com Prazo").await?;
    db::query!("UPDATE filing_packages SET deadline_id = {deadline_id} WHERE id = {pkg.id}")
        .update()
        .await?;
    let reloaded = FilingPackage::find_or_fail(pkg.id).await?;
    confirm_package(&reloaded, &fx.lawyer, reloaded.revision, true, None).await
}

async fn create_in_progress_deadline(firm_id: i64, case_id: i64) -> laravel::Result<Deadline> {
    create!(Deadline::factory() {
        firm_id: firm_id,
        legal_case_id: case_id,
        title: "Prazo Late Reply".to_string(),
        soft_deadline: civil::date(2026, 12, 26),
        fatal_deadline: civil::date(2026, 12, 28),
        workflow_status: Some(WorkflowStatus::InProgress),
    })
    .await
}

async fn seed_pre_migration_attempts(
    fx: &AutoFilingFixture,
    confirmed_id: i64,
    cancelled_id: i64,
    filed_id: i64,
) -> laravel::Result<()> {
    for id in [confirmed_id, cancelled_id, filed_id] {
        db::query!(
            "INSERT INTO filing_attempts (firm_id, filing_package_id, filer_channel, actor_user_id, status, error_code, created_at)
             VALUES ({fx.firm.id}, {id}, 'pje_mni', {fx.lawyer.id}, 'handoff_required', 'timeout_after_submit', NOW())"
        )
        .insert()
        .await?;
    }
    db::query!("UPDATE filing_packages SET status = 'cancelled' WHERE id = {cancelled_id}")
        .update()
        .await?;
    db::query!("UPDATE filing_packages SET status = 'filed' WHERE id = {filed_id}")
        .update()
        .await?;
    Ok(())
}
