use std::sync::Arc;
use std::time::Duration;

use app::models::deadline_workflow::WorkflowStatus;
use app::models::{ActivityLog, Deadline, FilingCredential, FilingPackage, Firm};
use app::services::court_filing::{
    BoxFuture, ChannelCapabilities, ChannelCapabilitySource, CourtFiler, CourtFilerError, FilingRequest,
    FilingSubmissionResult, PJE_MNI_CHANNEL, SubmitOutcome, cancel_package, confirm_package,
    ensure_credential_runnable, evaluate_availability, record_handoff_court_check, recover_stale_submitting_packages,
    submit_filing, submit_filing_with_timeouts,
};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, civil};
use serde_json::json;

use super::review_round3_locks::prepare_ready_package_on_case;
use super::{AutoFilingFixture, fixture_with_new_case, minimal_pdf, prepare_confirmed_package, setup_fixture};

struct StubOkFiler {
    protocol: &'static str,
}

impl CourtFiler for StubOkFiler {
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
                receipt_bytes: minimal_pdf(),
                receipt_mime: "application/pdf".to_string(),
                external_reference: None,
                evidence_screenshots: Vec::new(),
            })
        })
    }
}

#[derive(Clone, Copy)]
enum MidFlightAction {
    SweepThenCancel,
    SweepClearAndReconfirm,
}

struct MidFlightMutatingFiler {
    package_id: i64,
    actor: app::models::User,
    action: MidFlightAction,
    protocol: &'static str,
}

impl CourtFiler for MidFlightMutatingFiler {
    fn channel(&self) -> &'static str {
        PJE_MNI_CHANNEL
    }

    fn submit<'a>(
        &'a self,
        _request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        let (package_id, actor, action, protocol) = (self.package_id, self.actor.clone(), self.action, self.protocol);
        Box::pin(async move {
            run_midflight_mutation(package_id, &actor, action).await?;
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

async fn run_midflight_mutation(
    package_id: i64,
    actor: &app::models::User,
    action: MidFlightAction,
) -> Result<(), CourtFilerError> {
    let cutoff = laravel::now().timestamp() + 10.minutes();
    let recovered = recover_stale_submitting_packages(cutoff)
        .await
        .map_err(|_| CourtFilerError::handoff("sweep_failed"))?;
    assert!(recovered >= 1);
    let swept = FilingPackage::find_or_fail(package_id)
        .await
        .map_err(|_| CourtFilerError::handoff("reload_failed"))?;
    match action {
        MidFlightAction::SweepThenCancel => {
            cancel_package(&swept, actor, swept.revision)
                .await
                .map_err(|_| CourtFilerError::handoff("cancel_failed"))?;
        }
        MidFlightAction::SweepClearAndReconfirm => {
            let cleared = record_handoff_court_check(&swept, actor, swept.revision, true)
                .await
                .map_err(|_| CourtFilerError::handoff("check_failed"))?;
            confirm_package(&cleared, actor, cleared.revision, true, None)
                .await
                .map_err(|_| CourtFilerError::handoff("reconfirm_failed"))?;
        }
    }
    Ok(())
}

struct CloudA3EnabledCaps;

impl ChannelCapabilitySource for CloudA3EnabledCaps {
    fn capabilities(&self, _court_code: &str, firm: &Firm) -> ChannelCapabilities {
        ChannelCapabilities {
            mni_switch_on: true,
            mni_implemented: true,
            mni_endpoint_verified: true,
            cloud_a3_available: true,
            browser_implemented: false,
            firm_a1_custody_enabled: firm.court_filing_a1_custody_enabled,
        }
    }
}

#[laravel::test]
async fn finalize_filed_commits_deadline_and_audit_entries_in_same_transaction(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let dl = create_in_progress_deadline(fx.firm.id, fx.legal_case.id).await?;
    let pkg = prepare_confirmed_deadline_package(&fx, dl.id).await?;
    let filer = StubOkFiler {
        protocol: "MNI-ATOMIC-1",
    };
    let SubmitOutcome::Filed { package: filed, .. } =
        submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?
    else {
        panic!("expected Filed");
    };
    assert_eq!(filed.status, "filed");
    assert_eq!(Deadline::find_or_fail(dl.id).await?.workflow(), WorkflowStatus::Filed);
    assert_eq!(
        count_audit(fx.firm.id, "filing_package", pkg.id, "filing_package.filed").await?,
        1
    );
    assert_eq!(count_audit(fx.firm.id, "deadline", dl.id, "deadline.filed").await?, 1);
    Ok(())
}

#[laravel::test]
async fn storage_timeout_keeps_pre_persisted_protocol_and_refuses_absent_check(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Timeout Armazenamento").await?;
    let filer = StubOkFiler {
        protocol: "MNI-STORAGE-TIMEOUT-9",
    };
    let SubmitOutcome::HandoffRequired {
        package: handed,
        error_code,
        ..
    } = submit_filing_with_timeouts(
        &pkg,
        &fx.legal_case,
        &fx.lawyer,
        pkg.revision,
        None,
        &filer,
        Duration::from_secs(10),
        Duration::from_nanos(1),
    )
    .await?
    else {
        panic!("expected HandoffRequired on storage timeout");
    };
    assert_eq!(error_code, "receipt_storage_failed_after_submit");
    assert!(handed.handoff_requires_court_check);
    assert_eq!(handed.protocol_number_text().as_deref(), Some("MNI-STORAGE-TIMEOUT-9"));
    assert!(
        record_handoff_court_check(&handed, &fx.lawyer, handed.revision, true)
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn late_reply_keeps_protocol_and_receipt_when_package_was_cancelled_or_reconfirmed(
    _app: Application,
) -> laravel::Result<()> {
    let fx1 = setup_fixture(false).await?;
    let dl1 = create_in_progress_deadline(fx1.firm.id, fx1.legal_case.id).await?;
    let pkg1 = prepare_confirmed_deadline_package(&fx1, dl1.id).await?;
    let after1 = run_late_mutation(&fx1, &pkg1, MidFlightAction::SweepThenCancel, "MNI-LATE-CANCELLED").await?;
    assert_eq!(
        Deadline::find_or_fail(dl1.id).await?.workflow(),
        WorkflowStatus::InProgress
    );
    assert!(after1.filing_proof_id.is_some());

    let fx2 = fixture_with_new_case(&fx1, false).await?;
    let pkg2 = prepare_confirmed_package(&fx2, &fx2.lawyer, "Pacote Late Reconfirmado").await?;
    let after2 = run_late_mutation(
        &fx2,
        &pkg2,
        MidFlightAction::SweepClearAndReconfirm,
        "MNI-LATE-RECONFIRMED",
    )
    .await?;
    assert!(after2.court_checked_at.is_none());
    Ok(())
}

async fn run_late_mutation(
    fx: &AutoFilingFixture,
    pkg: &FilingPackage,
    action: MidFlightAction,
    protocol: &'static str,
) -> laravel::Result<FilingPackage> {
    let filer = MidFlightMutatingFiler {
        package_id: pkg.id,
        actor: fx.lawyer.clone(),
        action,
        protocol,
    };
    let SubmitOutcome::HandoffRequired {
        package, error_code, ..
    } = submit_filing(pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?
    else {
        panic!("expected HandoffRequired(late_reply_after_sweep)");
    };
    assert_eq!(error_code, "late_reply_after_sweep");
    assert_eq!(package.status, "handoff_required");
    assert!(package.handoff_requires_court_check);
    assert_eq!(package.protocol_number_text().as_deref(), Some(protocol));
    assert!(package.receipt_vault_document_id.is_some());
    Ok(package)
}

#[laravel::test]
async fn injected_capability_source_is_single_gate_for_cloud_a3_enrollment_and_runnable_check(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    app.swap_as(Arc::new(CloudA3EnabledCaps) as Arc<dyn ChannelCapabilitySource>);

    let index = app
        .get("/erp/juridico/certificados")
        .acting_as(&fx.lawyer)
        .header("x-inertia", "true")
        .await;
    index.assert_status(200);
    assert!(index.text().contains("\"cloud_a3_available\":true"));

    app.post("/erp/juridico/certificados/cloud-a3")
        .acting_as(&fx.lawyer)
        .json(json!({
            "provider": "vidaas",
            "label": "VIDaaS Gate Único",
            "subject_cn": "ADVOGADO CLOUD:123",
            "credential_ref": "vidaas-ref-gate-1",
            "consent_accepted": true,
            "consent_version": "2026-12-v1",
        }))
        .await
        .assert_status(302);

    let cred = FilingCredential::query()
        .filter(FilingCredential::firm_id.eq(fx.firm.id) & FilingCredential::kind.eq("cloud_a3"))
        .first_or_fail()
        .await?;
    let caps = CloudA3EnabledCaps.capabilities("5.02", &fx.firm);
    let avail = evaluate_availability("pje", &caps, vec![cred.clone()], laravel::now().timestamp());
    assert!(avail.cloud_a3_available);
    assert!(ensure_credential_runnable(&avail, &cred).is_ok());
    Ok(())
}

async fn count_audit(firm_id: i64, subject_type: &str, subject_id: i64, action: &str) -> laravel::Result<u64> {
    ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(firm_id)
                & ActivityLog::subject_type.eq(subject_type)
                & ActivityLog::subject_id.eq(subject_id)
                & ActivityLog::action.eq(action),
        )
        .count()
        .await
}

async fn prepare_confirmed_deadline_package(
    fx: &AutoFilingFixture,
    deadline_id: i64,
) -> laravel::Result<FilingPackage> {
    let pkg = prepare_ready_package_on_case(fx, "Pacote Prazo Atômico").await?;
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
        title: "Prazo Atômico".to_string(),
        soft_deadline: civil::date(2026, 12, 26),
        fatal_deadline: civil::date(2026, 12, 28),
        workflow_status: Some(WorkflowStatus::InProgress),
    })
    .await
}
