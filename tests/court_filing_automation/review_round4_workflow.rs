//! Independent-review follow-up workflow tests for #457 (findings 1, 4, 5, 6, 7b, 9, 10 & missing tests).

use std::sync::Arc;
use std::time::Duration;

use app::models::{ActivityLog, FilingPackage, LEVEL_SIGILOSO};
use app::services::court_filing::checklist::{PreflightAttachmentInput, compute_manifest_sha256};
use app::services::court_filing::{
    BoxFuture, CourtFiler, CourtFilerError, CourtFilingRateLimiter, DisabledCloudA3Signer, FakeClock, FakeCourtFiler,
    FakeMniCertificateProvider, FakeMniTransport, FilingRequest, FilingSubmissionResult, ManualCourtFiler,
    ManualReceiptInput, MniTransportError, PjeMniCourtFiler, SubmitOutcome, credentials,
    record_handoff_court_check_with_reason, submit_filing, submit_filing_detached, submit_filing_with_timeout,
};
use laravel::db;
use laravel::testing::prelude::*;
use tokio::sync::Notify;

use super::{
    AutoFilingFixture, enroll_test_a1, fixture_with_new_case, minimal_pdf, prepare_confirmed_package, setup_fixture,
};

const MOCK_HTTPS_MNI: &str = "https://mock-pje.example.test/pje/intercomunicacao";

#[laravel::test]
async fn dual_protocols_encrypted_discard_reason_and_replaced_unconfirmed_audit(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;

    assert_dual_protocols_persisted_and_cleared_on_filing(&fx, a1.id).await?;
    assert_replaced_unconfirmed_same_vs_diff(&fx, a1.id).await?;
    assert_discard_reason_encrypted_sigiloso(&fx, a1.id).await?;
    assert_discard_reason_encrypted_sealed(&fx, a1.id).await?;
    Ok(())
}

async fn assert_dual_protocols_persisted_and_cleared_on_filing(
    fx: &AutoFilingFixture,
    cred_id: i64,
) -> laravel::Result<()> {
    let cfx = fixture_with_new_case(fx, false).await?;
    let pkg = prepare_confirmed_package(&cfx, &cfx.lawyer, "Dual protocols").await?;
    let dual_err = MniTransportError::HandoffWithProtocol {
        code: "unreadable_court_reply",
        protocol_number: "PROT-FIRST-11".to_string(),
        protocol_unconfirmed: true,
        secondary_protocol: Some("PROT-SECOND-22".to_string()),
        court_message: None,
        filed_at: None,
    };
    let filer = build_fake_filer(cfx.lawyer.id, cred_id, dual_err);
    let _ = submit_filing(&pkg, &cfx.legal_case, &cfx.lawyer, pkg.revision, None, &filer).await?;

    let reloaded = FilingPackage::find_or_fail(pkg.id).await?;
    assert_eq!(reloaded.protocol_number_text().as_deref(), Some("PROT-FIRST-11"));
    assert_eq!(reloaded.secondary_protocol_text().as_deref(), Some("PROT-SECOND-22"));
    assert!(reloaded.protocol_unconfirmed);

    file_manual(&cfx, &reloaded, "PROT-SECOND-22").await?;
    let filed = FilingPackage::find_or_fail(pkg.id).await?;
    assert_eq!(filed.secondary_protocol_text(), None);
    Ok(())
}

async fn assert_replaced_unconfirmed_same_vs_diff(fx: &AutoFilingFixture, cred_id: i64) -> laravel::Result<()> {
    let same_fx = fixture_with_new_case(fx, false).await?;
    let same_pkg = trigger_unconfirmed_handoff(&same_fx, cred_id, "PROT-SAME-10").await?;
    file_manual(&same_fx, &same_pkg, "prot-same-10").await?;
    let same_log = latest_activity(same_fx.firm.id, same_pkg.id, "filing_package.filed").await?;
    assert_eq!(
        same_log.metadata["replaced_unconfirmed_protocol"],
        serde_json::json!(false)
    );
    assert!(same_log.metadata["replaced_unconfirmed_protocol_sha256"].is_null());

    let diff_fx = fixture_with_new_case(fx, false).await?;
    let diff_pkg = trigger_unconfirmed_handoff(&diff_fx, cred_id, "PROT-OLD-10").await?;
    file_manual(&diff_fx, &diff_pkg, "PROT-NEW-99").await?;
    let diff_log = latest_activity(diff_fx.firm.id, diff_pkg.id, "filing_package.filed").await?;
    assert_eq!(
        diff_log.metadata["replaced_unconfirmed_protocol"],
        serde_json::json!(true)
    );
    assert!(diff_log.metadata["replaced_unconfirmed_protocol_sha256"].is_string());
    Ok(())
}

async fn assert_discard_reason_encrypted_sigiloso(fx: &AutoFilingFixture, cred_id: i64) -> laravel::Result<()> {
    let sig_fx = fixture_with_new_case(fx, false).await?;
    let sig_pkg = trigger_unconfirmed_handoff(&sig_fx, cred_id, "PROT-SIG-1").await?;
    // Raised after the send: a lawyer outside the access list cannot attach to a sealed case.
    let (lvl, id) = (LEVEL_SIGILOSO, sig_fx.legal_case.id);
    db::query!("UPDATE legal_cases SET is_sealed = FALSE, confidentiality_level = {lvl} WHERE id = {id}")
        .update()
        .await?;
    let reason = "Conferido no portal: sigilo sensível sem protocolo.";
    record_handoff_court_check_with_reason(&sig_pkg, &sig_fx.lawyer, sig_pkg.revision, true, Some(reason)).await?;
    let log = latest_activity(sig_fx.firm.id, sig_pkg.id, "filing_package.court_check_recorded").await?;
    assert_eq!(log.metadata["has_discard_reason"], serde_json::json!(true));
    assert!(log.metadata.get("reason").is_none());
    let reloaded = FilingPackage::find_or_fail(sig_pkg.id).await?;
    assert_eq!(reloaded.court_check_reason_text().as_deref(), Some(reason));
    Ok(())
}

async fn assert_discard_reason_encrypted_sealed(fx: &AutoFilingFixture, cred_id: i64) -> laravel::Result<()> {
    let sealed_fx = fixture_with_new_case(fx, true).await?;
    let sealed_pkg = trigger_unconfirmed_handoff(&sealed_fx, cred_id, "PROT-SEAL-2").await?;
    let reason = "Conferido no segredo de justiça: não protocolado.";
    record_handoff_court_check_with_reason(&sealed_pkg, &sealed_fx.lawyer, sealed_pkg.revision, true, Some(reason))
        .await?;
    let log = latest_activity(sealed_fx.firm.id, sealed_pkg.id, "filing_package.court_check_recorded").await?;
    assert_eq!(log.metadata["has_discard_reason"], serde_json::json!(true));
    assert!(log.metadata.get("reason").is_none());
    let reloaded = FilingPackage::find_or_fail(sealed_pkg.id).await?;
    assert_eq!(reloaded.court_check_reason_text().as_deref(), Some(reason));
    Ok(())
}

#[laravel::test]
async fn v1_hash_deleted_vault_doc_instance_hash_and_double_db_error_and_disconnect_err(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    assert_v1_automated_refused_and_manual_marks_not_comparable(&fx).await?;
    assert_automated_refuses_deleted_vault_doc(&fx).await?;
    assert_automated_refuses_instance_change_by_hash(&fx).await?;
    assert_double_db_failure_returns_protocol(&fx).await?;
    assert_disconnect_err_outcome_runs_after_drop(&fx).await?;
    Ok(())
}

async fn assert_v1_automated_refused_and_manual_marks_not_comparable(fx: &AutoFilingFixture) -> laravel::Result<()> {
    let cfx = fixture_with_new_case(fx, false).await?;
    let pkg = prepare_confirmed_package(&cfx, &cfx.lawyer, "Legacy v1 package").await?;
    let v1_sha = compute_legacy_v1_hash(&pkg).await?;
    let (sha, id) = (v1_sha, pkg.id);
    db::query!("UPDATE filing_packages SET confirmation_sha256 = {sha} WHERE id = {id}")
        .update()
        .await?;
    let v1_pkg = FilingPackage::find_or_fail(pkg.id).await?;

    let err = submit_filing(
        &v1_pkg,
        &cfx.legal_case,
        &cfx.lawyer,
        v1_pkg.revision,
        None,
        &FakeCourtFiler::succeed_with("PROT-UNUSED", minimal_pdf(), "application/pdf"),
    )
    .await
    .err()
    .expect("automated send must refuse v1 hash");
    let err_msg = format!("{err:?}");
    assert!(err_msg.contains("formato anterior") && err_msg.contains("nova confirmação"));

    file_manual(&cfx, &v1_pkg, "PROT-V1-MAN-1").await?;
    let log = latest_activity(cfx.firm.id, v1_pkg.id, "filing_package.filed").await?;
    assert_eq!(
        log.metadata["manifest_verification"],
        serde_json::json!("v1_secrecy_not_comparable")
    );
    assert!(log.metadata["manifest_changed_since_confirmation"].is_null());
    Ok(())
}

async fn assert_automated_refuses_deleted_vault_doc(fx: &AutoFilingFixture) -> laravel::Result<()> {
    let del_fx = fixture_with_new_case(fx, false).await?;
    let del_pkg = prepare_confirmed_package(&del_fx, &del_fx.lawyer, "Deleted vault doc").await?;
    let id = del_pkg.id;
    db::query!(
        "UPDATE vault_documents SET deleted_at = NOW()
         WHERE id IN (SELECT vault_document_id FROM filing_package_attachments WHERE filing_package_id = {id})"
    )
    .update()
    .await?;
    let filer = FakeCourtFiler::succeed_with("PROT-DEL", minimal_pdf(), "application/pdf");
    let refused = submit_filing(
        &del_pkg,
        &del_fx.legal_case,
        &del_fx.lawyer,
        del_pkg.revision,
        None,
        &filer,
    )
    .await
    .err()
    .expect("a deleted document must stop the send");
    assert_eq!(refused.status(), 422, "{refused:?}");
    assert_eq!(FilingPackage::find_or_fail(id).await?.status, "confirmed");
    Ok(())
}

async fn assert_automated_refuses_instance_change_by_hash(fx: &AutoFilingFixture) -> laravel::Result<()> {
    let inst_fx = fixture_with_new_case(fx, false).await?;
    let inst_pkg = prepare_confirmed_package(&inst_fx, &inst_fx.lawyer, "Instance hash change").await?;
    let id = inst_fx.legal_case.id;
    db::query!("UPDATE legal_cases SET instance = 'second' WHERE id = {id}")
        .update()
        .await?;
    let inst_err = submit_filing(
        &inst_pkg,
        &inst_fx.legal_case,
        &inst_fx.lawyer,
        inst_pkg.revision,
        None,
        &FakeCourtFiler::succeed_with("PROT-INST", minimal_pdf(), "application/pdf"),
    )
    .await
    .err()
    .expect("instance change must be rejected by confirmation hash itself");
    assert!(format!("{inst_err:?}").contains("alterado após a confirmação"));
    Ok(())
}

/// A court that answers after the package row is gone, so neither of the two writes can save the number.
pub(super) struct DeletingRowFiler {
    pub package_id: i64,
    pub protocol: String,
    pub entered: Option<Arc<Notify>>,
    pub release: Option<Arc<Notify>>,
    pub done: Option<Arc<Notify>>,
}

impl CourtFiler for DeletingRowFiler {
    fn channel(&self) -> &'static str {
        "pje_mni"
    }

    fn submit<'a>(
        &'a self,
        _request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        let (pkg_id, proto) = (self.package_id, self.protocol.clone());
        let (entered, release, done) = (self.entered.clone(), self.release.clone(), self.done.clone());
        Box::pin(async move {
            if let Some(e) = entered {
                e.notify_one();
            }
            if let Some(r) = release {
                r.notified().await;
            }
            let _ = db::query!("DELETE FROM filing_packages WHERE id = {pkg_id}")
                .delete()
                .await;
            if let Some(d) = done {
                d.notify_one();
            }
            Ok(FilingSubmissionResult {
                protocol_number: proto,
                filed_at: laravel::now().timestamp(),
                receipt_bytes: minimal_pdf(),
                receipt_mime: "application/pdf".to_string(),
                external_reference: None,
                evidence_screenshots: Vec::new(),
            })
        })
    }
}

async fn assert_double_db_failure_returns_protocol(fx: &AutoFilingFixture) -> laravel::Result<()> {
    let cfx = fixture_with_new_case(fx, false).await?;
    let pkg = prepare_confirmed_package(&cfx, &cfx.lawyer, "Double DB error").await?;
    let filer = DeletingRowFiler {
        package_id: pkg.id,
        protocol: "PROT-DOUBLE-DB-99".to_string(),
        entered: None,
        release: None,
        done: None,
    };
    let timeout = Duration::from_secs(5);
    let outcome =
        submit_filing_with_timeout(&pkg, &cfx.legal_case, &cfx.lawyer, pkg.revision, None, &filer, timeout).await?;
    let SubmitOutcome::AnswerNotSaved(answer) = outcome else {
        panic!("the number must come back when it could not be saved");
    };
    assert_eq!(answer.protocol_number.as_deref(), Some("PROT-DOUBLE-DB-99"));
    assert!(answer.may_have_been_sent && answer.accepted);
    Ok(())
}

async fn assert_disconnect_err_outcome_runs_after_drop(fx: &AutoFilingFixture) -> laravel::Result<()> {
    let disc_fx = fixture_with_new_case(fx, false).await?;
    let disc_pkg = prepare_confirmed_package(&disc_fx, &disc_fx.lawyer, "Disconnect err log").await?;
    let (entered, release, done) = (
        Arc::new(Notify::new()),
        Arc::new(Notify::new()),
        Arc::new(Notify::new()),
    );
    let disc_filer = Arc::new(DeletingRowFiler {
        package_id: disc_pkg.id,
        protocol: "PROT-DISC-ERR-1".to_string(),
        entered: Some(entered.clone()),
        release: Some(release.clone()),
        done: Some(done.clone()),
    });
    let mut fut = Box::pin(submit_filing_detached(
        disc_pkg.clone(),
        disc_fx.legal_case.clone(),
        disc_fx.lawyer.clone(),
        disc_pkg.revision,
        None,
        disc_filer,
    ));
    tokio::select! {
        _ = &mut fut => panic!("expected disconnect before completion"),
        _ = entered.notified() => {}
    }
    drop(fut);
    release.notify_one();
    tokio::time::timeout(Duration::from_secs(3), done.notified())
        .await
        .expect("detached Err branch completed after caller disconnected");
    tokio::time::sleep(Duration::from_millis(50)).await;
    Ok(())
}

async fn file_manual(fx: &AutoFilingFixture, pkg: &FilingPackage, protocol: &str) -> laravel::Result<()> {
    let _ = submit_filing(
        pkg,
        &fx.legal_case,
        &fx.lawyer,
        pkg.revision,
        Some(ManualReceiptInput {
            protocol_number: protocol.to_string(),
            filed_at: laravel::now().timestamp(),
            receipt_bytes: minimal_pdf(),
        }),
        &ManualCourtFiler,
    )
    .await?;
    Ok(())
}

async fn trigger_unconfirmed_handoff(
    fx: &AutoFilingFixture,
    cred_id: i64,
    proto: &str,
) -> laravel::Result<FilingPackage> {
    let pkg = prepare_confirmed_package(fx, &fx.lawyer, &format!("Unconfirmed {proto}")).await?;
    let err = MniTransportError::HandoffWithProtocol {
        code: "mni_rejected_by_court",
        protocol_number: proto.to_string(),
        protocol_unconfirmed: true,
        secondary_protocol: None,
        court_message: None,
        filed_at: None,
    };
    let filer = build_fake_filer(fx.lawyer.id, cred_id, err);
    let SubmitOutcome::HandoffRequired { package, .. } =
        submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?
    else {
        panic!("expected HandoffRequired");
    };
    Ok(package)
}

async fn compute_legacy_v1_hash(pkg: &FilingPackage) -> laravel::Result<String> {
    let atts = app::models::FilingPackageAttachment::query()
        .filter(app::models::FilingPackageAttachment::filing_package_id.eq(pkg.id))
        .order_by(app::models::FilingPackageAttachment::position.asc())
        .get()
        .await?;
    let inputs: Vec<PreflightAttachmentInput> = atts
        .into_iter()
        .map(|a| PreflightAttachmentInput {
            position: a.position,
            role: a.role,
            mime_type: a.mime_type,
            size_bytes: a.size_bytes,
            document_sha256: a.document_sha256,
        })
        .collect();
    Ok(compute_manifest_sha256(
        "00012343220235020001",
        &pkg.court_code,
        &pkg.petition_kind,
        &inputs,
    ))
}

async fn latest_activity(firm_id: i64, package_id: i64, action: &str) -> laravel::Result<ActivityLog> {
    Ok(ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(firm_id)
                & ActivityLog::subject_id.eq(Some(package_id))
                & ActivityLog::action.eq(action.to_string()),
        )
        .order_by(ActivityLog::id.desc())
        .first()
        .await?
        .expect("expected activity log"))
}

fn build_fake_filer(user_id: i64, cred_id: i64, err: MniTransportError) -> PjeMniCourtFiler {
    let cert_provider = Arc::new(FakeMniCertificateProvider::default());
    PjeMniCourtFiler::new(
        user_id,
        Some(cred_id),
        Arc::new(FakeMniTransport::fail(err)),
        Arc::new(DisabledCloudA3Signer),
        Arc::new(CourtFilingRateLimiter::new(20, 60_000, Arc::new(FakeClock::new(100)))),
    )
    .with_cert_provider(cert_provider)
    .with_test_endpoint(MOCK_HTTPS_MNI)
}
