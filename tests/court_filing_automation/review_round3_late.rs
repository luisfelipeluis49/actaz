use std::sync::Arc;
use std::time::Duration;

use app::models::deadline_workflow::WorkflowStatus;
use app::models::{ActivityLog, Deadline, FilingPackage, FilingProof, LegalCase, User, VaultDocument};
use app::services::court_filing::{
    BoxFuture, CourtFiler, CourtFilerError, FilingRequest, FilingSubmissionResult, ManualCourtFiler,
    ManualReceiptInput, PJE_MNI_CHANNEL, SubmitOutcome, cancel_package, confirm_package, other_court_numbers,
    record_handoff_court_check, recover_stale_submitting_packages, submit_filing, submit_filing_with_storage,
};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use sha2::{Digest, Sha256};
use tokio::sync::Notify;

use super::review_round3_recovery::{
    ControlledReceiptStorage, count_audit, create_in_progress_deadline, prepare_confirmed_deadline_package,
};
use super::{AutoFilingFixture, fixture_with_new_case, minimal_pdf, prepare_confirmed_package, setup_fixture};

#[derive(Clone, Copy)]
enum MidFlightAction {
    StallSweep,
    CancelAfterSweep,
    ClearAndReconfirm,
    ManualFile(&'static str),
    SeedProtocol(&'static str),
}

struct MidFlightFiler {
    package_id: i64,
    legal_case: LegalCase,
    actor: User,
    action: MidFlightAction,
    reply: Result<&'static str, CourtFilerError>,
}

impl CourtFiler for MidFlightFiler {
    fn channel(&self) -> &'static str {
        PJE_MNI_CHANNEL
    }

    fn submit<'a>(
        &'a self,
        _request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        let (pkg_id, legal_case, actor, action, reply) = (
            self.package_id,
            self.legal_case.clone(),
            self.actor.clone(),
            self.action,
            self.reply.clone(),
        );
        Box::pin(async move {
            apply_midflight_action(pkg_id, &legal_case, &actor, action).await?;
            let protocol = reply?;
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

async fn apply_midflight_action(
    package_id: i64,
    legal_case: &LegalCase,
    actor: &User,
    action: MidFlightAction,
) -> Result<(), CourtFilerError> {
    let cutoff = laravel::now().timestamp() + 10.minutes();
    recover_stale_submitting_packages(cutoff)
        .await
        .map_err(|_| CourtFilerError::handoff("sweep_failed"))?;
    let swept = FilingPackage::find_or_fail(package_id)
        .await
        .map_err(|_| CourtFilerError::handoff("reload_failed"))?;
    apply_post_sweep_action(&swept, legal_case, actor, action).await
}

async fn apply_post_sweep_action(
    swept: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    action: MidFlightAction,
) -> Result<(), CourtFilerError> {
    match action {
        MidFlightAction::StallSweep => Ok(()),
        MidFlightAction::CancelAfterSweep => cancel_package(swept, actor, swept.revision)
            .await
            .map(|_| ())
            .map_err(|_| CourtFilerError::handoff("cancel_failed")),
        MidFlightAction::ClearAndReconfirm => clear_and_reconfirm(swept, actor).await,
        MidFlightAction::ManualFile(proto) => file_manual_midflight(swept, legal_case, actor, proto).await,
        MidFlightAction::SeedProtocol(proto) => seed_protocol_midflight(swept.id, proto).await,
    }
}

async fn clear_and_reconfirm(swept: &FilingPackage, actor: &User) -> Result<(), CourtFilerError> {
    let cleared = record_handoff_court_check(swept, actor, swept.revision, true)
        .await
        .map_err(|_| CourtFilerError::handoff("check_failed"))?;
    confirm_package(&cleared, actor, cleared.revision, true, None)
        .await
        .map(|_| ())
        .map_err(|_| CourtFilerError::handoff("reconfirm_failed"))
}

async fn file_manual_midflight(
    swept: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    proto: &str,
) -> Result<(), CourtFilerError> {
    let manual = ManualReceiptInput {
        protocol_number: proto.to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_bytes: minimal_pdf(),
    };
    submit_filing(
        swept,
        legal_case,
        actor,
        swept.revision,
        Some(manual),
        &ManualCourtFiler,
    )
    .await
    .map(|_| ())
    .map_err(|_| CourtFilerError::handoff("manual_failed"))
}

async fn seed_protocol_midflight(package_id: i64, proto: &str) -> Result<(), CourtFilerError> {
    let enc = laravel::crypt::encrypt_string(proto).map_err(|_| CourtFilerError::handoff("enc_failed"))?;
    db::query!("UPDATE filing_packages SET protocol_number_encrypted = {enc} WHERE id = {package_id}")
        .update()
        .await
        .map(|_| ())
        .map_err(|_| CourtFilerError::handoff("seed_failed"))
}

#[laravel::test]
async fn late_reply_saves_protocol_and_refuses_absent_while_vault_storage_is_held_open(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let dl = create_in_progress_deadline(fx.firm.id, fx.legal_case.id).await?;
    let pkg = prepare_confirmed_deadline_package(&fx, dl.id).await?;
    let storage = ControlledReceiptStorage::new();
    let (entered, release) = (storage.entered.clone(), storage.release.clone());
    let filer = midflight_filer(&fx, pkg.id, MidFlightAction::StallSweep, Ok("MNI-B1-HELD"));
    let submit_fut = submit_filing_with_storage(
        &pkg,
        &fx.legal_case,
        &fx.lawyer,
        pkg.revision,
        None,
        &filer,
        Duration::from_secs(10),
        Duration::from_secs(5),
        &storage,
    );
    let (out, check_res) = tokio::join!(
        submit_fut,
        verify_b1_state_while_held(entered, release, pkg.id, &fx.lawyer)
    );
    check_res?;
    assert_b1_final_outcome(out?, dl.id).await
}

async fn assert_b1_final_outcome(outcome: SubmitOutcome, deadline_id: i64) -> laravel::Result<()> {
    let SubmitOutcome::HandoffRequired {
        package, error_code, ..
    } = outcome
    else {
        panic!("expected HandoffRequired(late_reply_after_sweep)");
    };
    assert_eq!(error_code, "late_reply_after_sweep");
    assert!(package.receipt_vault_document_id.is_some());
    assert!(package.filing_proof_id.is_none());
    assert_eq!(
        Deadline::find_or_fail(deadline_id).await?.workflow(),
        WorkflowStatus::InProgress
    );
    Ok(())
}

async fn verify_b1_state_while_held(
    entered: Arc<Notify>,
    release: Arc<Notify>,
    package_id: i64,
    lawyer: &User,
) -> laravel::Result<()> {
    entered.notified().await;
    let during = FilingPackage::find_or_fail(package_id).await?;
    assert_eq!(during.status, "handoff_required");
    assert!(during.handoff_requires_court_check);
    assert_eq!(during.protocol_number_text().as_deref(), Some("MNI-B1-HELD"));
    assert!(during.receipt_vault_document_id.is_none());
    assert!(
        record_handoff_court_check(&during, lawyer, during.revision, true)
            .await
            .is_err()
    );
    release.notify_one();
    Ok(())
}

#[laravel::test]
async fn late_reply_on_already_filed_package_distinguishes_same_and_different_protocol(
    _app: Application,
) -> laravel::Result<()> {
    // Case 1: different protocol -> conflict warning attempt + audit hash, no second proof/file.
    let fx1 = setup_fixture(false).await?;
    let dl1 = create_in_progress_deadline(fx1.firm.id, fx1.legal_case.id).await?;
    let pkg1 = prepare_confirmed_deadline_package(&fx1, dl1.id).await?;
    let f1 = midflight_filer(
        &fx1,
        pkg1.id,
        MidFlightAction::ManualFile("MANUAL-ORIG-1"),
        Ok("COURT-LATE-DUP-2"),
    );
    assert_already_filed_conflict(&fx1, dl1.id, &pkg1, &f1, "MANUAL-ORIG-1", "COURT-LATE-DUP-2").await?;

    // Case 2: same protocol (ignoring formatting/case) -> confirmed attempt, no false alarm.
    let fx2 = fixture_with_new_case(&fx1, false).await?;
    let dl2 = create_in_progress_deadline(fx2.firm.id, fx2.legal_case.id).await?;
    let pkg2 = prepare_confirmed_deadline_package(&fx2, dl2.id).await?;
    let f2 = midflight_filer(
        &fx2,
        pkg2.id,
        MidFlightAction::ManualFile("MANUAL-2026/001"),
        Ok("manual 2026.001"),
    );
    assert_already_filed_confirmed(&fx2, dl2.id, &pkg2, &f2, "MANUAL-2026/001").await
}

async fn assert_already_filed_conflict(
    fx: &AutoFilingFixture,
    deadline_id: i64,
    pkg: &FilingPackage,
    filer: &MidFlightFiler,
    orig_proto: &str,
    second_plain: &str,
) -> laravel::Result<()> {
    let SubmitOutcome::AlreadyFiledLateReply {
        package,
        attempt,
        error_code,
        matches_existing,
        other_protocol,
    } = submit_filing(pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, filer).await?
    else {
        panic!("expected AlreadyFiledLateReply conflict");
    };
    assert!(!matches_existing);
    assert_eq!(error_code, "late_reply_on_filed_package");
    assert_eq!(attempt.status, "handoff_required");
    assert_eq!(package.status, "filed");
    assert_eq!(package.protocol_number_text().as_deref(), Some(orig_proto));
    assert_eq!(other_protocol.as_deref(), Some(second_plain));
    assert_eq!(attempt.court_numbers(), [second_plain]);
    assert_eq!(
        other_court_numbers(&package, std::slice::from_ref(&attempt)),
        [second_plain]
    );
    assert_already_filed_side_effects(fx, deadline_id, pkg.id, second_plain).await
}

async fn assert_already_filed_confirmed(
    fx: &AutoFilingFixture,
    deadline_id: i64,
    pkg: &FilingPackage,
    filer: &MidFlightFiler,
    orig_proto: &str,
) -> laravel::Result<()> {
    let SubmitOutcome::AlreadyFiledLateReply {
        package,
        attempt,
        error_code,
        matches_existing,
        other_protocol,
    } = submit_filing(pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, filer).await?
    else {
        panic!("expected AlreadyFiledLateReply confirmed");
    };
    assert!(matches_existing);
    assert_eq!(other_protocol, None);
    assert!(other_court_numbers(&package, std::slice::from_ref(&attempt)).is_empty());
    assert_eq!(error_code, "late_reply_confirmed_filed_protocol");
    assert_eq!(attempt.status, "submitted");
    assert_eq!(package.status, "filed");
    assert_eq!(package.protocol_number_text().as_deref(), Some(orig_proto));
    let proofs = FilingProof::query()
        .filter(FilingProof::deadline_id.eq(deadline_id))
        .count()
        .await?;
    let receipts = VaultDocument::query()
        .filter(VaultDocument::legal_case_id.eq(Some(fx.legal_case.id)) & VaultDocument::kind.eq("receipt"))
        .count()
        .await?;
    assert_eq!((proofs, receipts), (1, 1));
    Ok(())
}

async fn assert_already_filed_side_effects(
    fx: &AutoFilingFixture,
    deadline_id: i64,
    package_id: i64,
    second_plain: &str,
) -> laravel::Result<()> {
    let proofs = FilingProof::query()
        .filter(FilingProof::deadline_id.eq(deadline_id))
        .count()
        .await?;
    let receipts = VaultDocument::query()
        .filter(VaultDocument::legal_case_id.eq(Some(fx.legal_case.id)) & VaultDocument::kind.eq("receipt"))
        .count()
        .await?;
    assert_eq!(proofs, 1, "must not create a second FilingProof");
    assert_eq!(receipts, 1, "must not store a second Vault receipt");
    assert_already_filed_audit_hash(fx.firm.id, package_id, second_plain).await
}

async fn assert_already_filed_audit_hash(firm_id: i64, package_id: i64, second_plain: &str) -> laravel::Result<()> {
    let action = "filing_package.late_reply_on_filed_package";
    assert_eq!(count_audit(firm_id, "filing_package", package_id, action).await?, 1);
    let log = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(firm_id) & ActivityLog::subject_id.eq(package_id) & ActivityLog::action.eq(action),
        )
        .first_or_fail()
        .await?;
    let expected_sha = hex::encode(Sha256::digest(second_plain.as_bytes()));
    assert_eq!(log.metadata["protocol_sha256"], expected_sha);
    assert!(!log.metadata.to_string().contains(second_plain));
    Ok(())
}

#[laravel::test]
async fn saved_protocol_is_never_overwritten_and_second_protocol_is_logged_as_hash_only(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Sem Sobrescrita").await?;
    let filer = midflight_filer(
        &fx,
        pkg.id,
        MidFlightAction::SeedProtocol("MNI-FIRST-KEEP-1"),
        Ok("MNI-SECOND-DROP-2"),
    );

    let SubmitOutcome::HandoffRequired { package, .. } =
        submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?
    else {
        panic!("expected HandoffRequired");
    };
    assert_eq!(package.protocol_number_text().as_deref(), Some("MNI-FIRST-KEEP-1"));
    let log = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(fx.firm.id)
                & ActivityLog::subject_id.eq(pkg.id)
                & ActivityLog::action.eq("filing_package.late_reply_recorded"),
        )
        .first_or_fail()
        .await?;
    let expected_sha = hex::encode(Sha256::digest(b"MNI-SECOND-DROP-2"));
    assert_eq!(log.metadata["second_protocol_sha256"], expected_sha);
    assert!(!log.metadata.to_string().contains("MNI-SECOND-DROP-2"));
    Ok(())
}

#[laravel::test]
async fn late_unclear_error_after_sweep_clear_and_reconfirm_re_flags_instead_of_409(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Erro Tardio").await?;
    let filer = midflight_filer(
        &fx,
        pkg.id,
        MidFlightAction::ClearAndReconfirm,
        Err(CourtFilerError::handoff("timeout_after_submit")),
    );

    let SubmitOutcome::HandoffRequired {
        package, error_code, ..
    } = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?
    else {
        panic!("expected late unclear error to re-flag package instead of 409");
    };
    assert_eq!(error_code, "timeout_after_submit");
    assert_eq!(package.status, "handoff_required");
    assert!(package.handoff_requires_court_check);
    assert!(package.court_checked_at.is_none());
    Ok(())
}

#[laravel::test]
async fn late_reply_keeps_protocol_and_vault_receipt_when_package_was_cancelled_or_reconfirmed(
    _app: Application,
) -> laravel::Result<()> {
    let fx1 = setup_fixture(false).await?;
    let dl1 = create_in_progress_deadline(fx1.firm.id, fx1.legal_case.id).await?;
    let pkg1 = prepare_confirmed_deadline_package(&fx1, dl1.id).await?;
    let after1 = run_late_ok(&fx1, &pkg1, MidFlightAction::CancelAfterSweep, "MNI-LATE-CANCELLED-1").await?;
    assert!(after1.filing_proof_id.is_none());
    assert_eq!(
        Deadline::find_or_fail(dl1.id).await?.workflow(),
        WorkflowStatus::InProgress
    );

    let fx2 = fixture_with_new_case(&fx1, false).await?;
    let pkg2 = prepare_confirmed_package(&fx2, &fx2.lawyer, "Pacote Late Reconfirmado").await?;
    let after2 = run_late_ok(
        &fx2,
        &pkg2,
        MidFlightAction::ClearAndReconfirm,
        "MNI-LATE-RECONFIRMED-2",
    )
    .await?;
    assert!(after2.court_checked_at.is_none());
    Ok(())
}

async fn run_late_ok(
    fx: &AutoFilingFixture,
    pkg: &FilingPackage,
    action: MidFlightAction,
    proto: &'static str,
) -> laravel::Result<FilingPackage> {
    let filer = midflight_filer(fx, pkg.id, action, Ok(proto));
    let SubmitOutcome::HandoffRequired { package, .. } =
        submit_filing(pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?
    else {
        panic!("expected HandoffRequired({proto})");
    };
    assert!(package.handoff_requires_court_check);
    assert_eq!(package.protocol_number_text().as_deref(), Some(proto));
    assert!(package.receipt_vault_document_id.is_some());
    Ok(package)
}

fn midflight_filer(
    fx: &AutoFilingFixture,
    package_id: i64,
    action: MidFlightAction,
    reply: Result<&'static str, CourtFilerError>,
) -> MidFlightFiler {
    MidFlightFiler {
        package_id,
        legal_case: fx.legal_case.clone(),
        actor: fx.lawyer.clone(),
        action,
        reply,
    }
}
