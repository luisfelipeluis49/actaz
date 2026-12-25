use std::sync::Arc;
use std::time::Duration;

use app::models::deadline_workflow::WorkflowStatus;
use app::models::{
    ActivityLog, Deadline, FilingCredential, FilingPackage, FilingProof, Firm, LegalCase, User, VaultDocument,
};
use app::services::court_filing::{
    BoxFuture, ChannelCapabilities, ChannelCapabilitySource, CourtFiler, CourtFilerError, FilingRequest,
    FilingSubmissionResult, ManualCourtFiler, ManualReceiptInput, PJE_MNI_CHANNEL, ReceiptStorage, SubmitOutcome,
    VaultReceiptStorage, confirm_package, ensure_credential_runnable, evaluate_availability,
    record_handoff_court_check, record_handoff_court_check_with_reason, submit_filing, submit_filing_with_storage,
};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::json;
use tokio::sync::Notify;

use super::review_round3_locks::prepare_ready_package_on_case;
use super::{AutoFilingFixture, minimal_pdf, prepare_confirmed_package, setup_fixture};

pub(super) struct StubOkFiler {
    pub protocol: &'static str,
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

/// Deterministic `ReceiptStorage` test double: notifies `entered` when storage begins, then awaits
/// `release` up to `upload_timeout` without holding any database connection or transaction.
pub(super) struct ControlledReceiptStorage {
    pub entered: Arc<Notify>,
    pub release: Arc<Notify>,
}

impl ControlledReceiptStorage {
    pub fn new() -> Self {
        Self {
            entered: Arc::new(Notify::new()),
            release: Arc::new(Notify::new()),
        }
    }
}

impl ReceiptStorage for ControlledReceiptStorage {
    fn store_filing_receipt<'a>(
        &'a self,
        firm_id: i64,
        deadline_id: Option<i64>,
        legal_case: &'a LegalCase,
        actor: &'a User,
        result: &'a FilingSubmissionResult,
        upload_timeout: Duration,
    ) -> BoxFuture<'a, laravel::Result<(Option<i64>, Option<i64>)>> {
        let (entered, release) = (self.entered.clone(), self.release.clone());
        Box::pin(async move {
            entered.notify_one();
            tokio::time::timeout(upload_timeout, release.notified())
                .await
                .map_err(|_| laravel::abort_with(504, "Tempo esgotado ao arquivar o comprovante."))?;
            VaultReceiptStorage
                .store_filing_receipt(firm_id, deadline_id, legal_case, actor, result, upload_timeout)
                .await
        })
    }

    fn store_late_reply_vault_receipt<'a>(
        &'a self,
        legal_case: &'a LegalCase,
        actor: &'a User,
        result: &'a FilingSubmissionResult,
        upload_timeout: Duration,
    ) -> BoxFuture<'a, laravel::Result<i64>> {
        let (entered, release) = (self.entered.clone(), self.release.clone());
        Box::pin(async move {
            entered.notify_one();
            tokio::time::timeout(upload_timeout, release.notified())
                .await
                .map_err(|_| laravel::abort_with(504, "Tempo esgotado ao arquivar o comprovante."))?;
            VaultReceiptStorage
                .store_late_reply_vault_receipt(legal_case, actor, result, upload_timeout)
                .await
        })
    }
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
    let storage = ControlledReceiptStorage::new();
    let entered = storage.entered.clone();
    let submit_fut = submit_filing_with_storage(
        &pkg,
        &fx.legal_case,
        &fx.lawyer,
        pkg.revision,
        None,
        &filer,
        Duration::from_secs(10),
        Duration::from_millis(80),
        &storage,
    );
    let (outcome, check_res) = tokio::join!(
        submit_fut,
        assert_protocol_persisted_during_wait(entered, pkg.id, &fx.lawyer, "MNI-STORAGE-TIMEOUT-9")
    );
    check_res?;
    assert_storage_timeout_handoff(outcome?, &fx.lawyer, "MNI-STORAGE-TIMEOUT-9").await
}

async fn assert_protocol_persisted_during_wait(
    entered: Arc<Notify>,
    package_id: i64,
    lawyer: &User,
    expected_proto: &str,
) -> laravel::Result<()> {
    entered.notified().await;
    let during = FilingPackage::find_or_fail(package_id).await?;
    assert_eq!(during.status, "submitting");
    assert_eq!(
        during.protocol_number_text().as_deref(),
        Some(expected_proto),
        "protocol must already be saved in DB while storage is still waiting"
    );
    assert!(
        record_handoff_court_check(&during, lawyer, during.revision, true)
            .await
            .is_err()
    );
    Ok(())
}

async fn assert_storage_timeout_handoff(
    outcome: SubmitOutcome,
    lawyer: &User,
    expected_proto: &str,
) -> laravel::Result<()> {
    let SubmitOutcome::HandoffRequired {
        package: handed,
        error_code,
        ..
    } = outcome
    else {
        panic!("expected HandoffRequired on storage timeout");
    };
    assert_eq!(error_code, "receipt_storage_failed_after_submit");
    assert!(handed.handoff_requires_court_check);
    assert_eq!(handed.protocol_number_text().as_deref(), Some(expected_proto));
    assert_confirmed_protocol_cannot_be_discarded(&handed, lawyer, expected_proto).await
}

/// A number the court confirmed stays, even when the lawyer writes a valid reason (#457).
async fn assert_confirmed_protocol_cannot_be_discarded(
    handed: &FilingPackage,
    lawyer: &User,
    expected_proto: &str,
) -> laravel::Result<()> {
    assert!(!handed.protocol_unconfirmed);
    for reason in [None, Some("Conferido no PJe: não há protocolo nos autos.")] {
        let refused = record_handoff_court_check_with_reason(handed, lawyer, handed.revision, true, reason).await;
        assert!(refused.is_err(), "a confirmed protocol must never be discarded");
    }
    let kept = FilingPackage::find_or_fail(handed.id).await?;
    assert!(kept.handoff_requires_court_check);
    assert_eq!(kept.protocol_number_text().as_deref(), Some(expected_proto));
    Ok(())
}

#[laravel::test]
async fn failed_timezone_lookup_before_storage_leaves_no_orphan_filing_proof(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let dl = create_in_progress_deadline(fx.firm.id, fx.legal_case.id).await?;
    let pkg = prepare_confirmed_deadline_package(&fx, dl.id).await?;
    // `Timestamp::MIN` is in the past (passes `validate_filed_at`) but underflows `in_tz("America/Sao_Paulo")`
    // inside `prepare_deadline_precheck` -> `filed_after`, proving storage never runs on precheck error.
    let manual = ManualReceiptInput {
        protocol_number: "MANUAL-TZ-FAIL-1".to_string(),
        filed_at: laravel::time::Timestamp::MIN,
        receipt_bytes: minimal_pdf(),
    };
    assert!(
        submit_filing(
            &pkg,
            &fx.legal_case,
            &fx.lawyer,
            pkg.revision,
            Some(manual),
            &ManualCourtFiler
        )
        .await
        .is_err()
    );
    assert_no_orphan_proof_or_receipt(dl.id, fx.legal_case.id, pkg.id).await
}

#[laravel::test]
async fn manual_receipt_refuses_mismatched_saved_protocol_and_accepts_reformatted_match(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let dl = create_in_progress_deadline(fx.firm.id, fx.legal_case.id).await?;
    let pkg = prepare_confirmed_deadline_package(&fx, dl.id).await?;
    let saved = "MNI-2026/001.42";
    let enc = laravel::crypt::encrypt_string(saved)?;
    db::query!(
        "UPDATE filing_packages
         SET status = 'handoff_required', handoff_requires_court_check = TRUE, protocol_number_encrypted = {enc}
         WHERE id = {pkg.id}"
    )
    .update()
    .await?;
    let flagged = FilingPackage::find_or_fail(pkg.id).await?;

    // Different protocol -> refused in claim before storing anything, naming the saved protocol.
    let mismatch = ManualReceiptInput {
        protocol_number: "OUTRO-999".to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_bytes: minimal_pdf(),
    };
    let err = submit_filing(
        &flagged,
        &fx.legal_case,
        &fx.lawyer,
        flagged.revision,
        Some(mismatch),
        &ManualCourtFiler,
    )
    .await
    .err()
    .expect("mismatched protocol must be refused");
    assert!(err.to_string().contains(saved), "error must show saved protocol: {err}");
    assert_zero_proofs_and_receipts(dl.id, fx.legal_case.id).await?;

    // Same letters and digits with different formatting/case -> accepted, canonical saved number in both.
    assert_reformatted_manual_match_succeeds(&fx, &flagged, saved, "mni 2026-001 42").await
}

async fn assert_zero_proofs_and_receipts(deadline_id: i64, case_id: i64) -> laravel::Result<()> {
    let proofs = FilingProof::query()
        .filter(FilingProof::deadline_id.eq(deadline_id))
        .count()
        .await?;
    let receipts = VaultDocument::query()
        .filter(VaultDocument::legal_case_id.eq(Some(case_id)) & VaultDocument::kind.eq("receipt"))
        .count()
        .await?;
    assert_eq!((proofs, receipts), (0, 0));
    Ok(())
}

async fn assert_reformatted_manual_match_succeeds(
    fx: &AutoFilingFixture,
    flagged: &FilingPackage,
    canonical: &str,
    typed: &str,
) -> laravel::Result<()> {
    let matched = ManualReceiptInput {
        protocol_number: typed.to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_bytes: minimal_pdf(),
    };
    let SubmitOutcome::Filed {
        package,
        filing_proof_id,
        ..
    } = submit_filing(
        flagged,
        &fx.legal_case,
        &fx.lawyer,
        flagged.revision,
        Some(matched),
        &ManualCourtFiler,
    )
    .await?
    else {
        panic!("expected Filed for reformatted matching protocol");
    };
    assert_eq!(package.protocol_number_text().as_deref(), Some(canonical));
    let proof = FilingProof::find_or_fail(filing_proof_id.expect("proof id")).await?;
    assert_eq!(proof.protocol_number_text()?, canonical);
    Ok(())
}

async fn assert_no_orphan_proof_or_receipt(deadline_id: i64, case_id: i64, package_id: i64) -> laravel::Result<()> {
    let proof_count = FilingProof::query()
        .filter(FilingProof::deadline_id.eq(deadline_id))
        .count()
        .await?;
    let receipt_docs = VaultDocument::query()
        .filter(VaultDocument::legal_case_id.eq(Some(case_id)) & VaultDocument::kind.eq("receipt"))
        .count()
        .await?;
    assert_eq!(
        proof_count, 0,
        "failed precheck must leave zero orphan FilingProof rows"
    );
    assert_eq!(receipt_docs, 0, "failed precheck must leave zero orphan Vault receipts");
    assert_eq!(
        Deadline::find_or_fail(deadline_id).await?.workflow(),
        WorkflowStatus::InProgress
    );
    assert_eq!(FilingPackage::find_or_fail(package_id).await?.status, "confirmed");
    Ok(())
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
        .header("x-inertia-version", crate::common::inertia::asset_version(&app).await)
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

pub(super) async fn count_audit(
    firm_id: i64,
    subject_type: &str,
    subject_id: i64,
    action: &str,
) -> laravel::Result<u64> {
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

pub(super) async fn prepare_confirmed_deadline_package(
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

pub(super) async fn create_in_progress_deadline(firm_id: i64, case_id: i64) -> laravel::Result<Deadline> {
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
