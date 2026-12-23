//! Review round tests for PR #458 — manual v1/drift acceptance, detached error/panic/background,
//! vault attachment secrecy drift, instance/sigiloso hash alignment, and default gate order (points 2, 4, 8, 9).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use app::models::{ActivityLog, FilingPackage, FilingPackageAttachment, LEVEL_NORMAL, LEVEL_SIGILOSO, LegalCase};
use app::services::court_filing::checklist::{
    ConfirmedAttachmentInput, PreflightAttachmentInput, compute_confirmed_manifest_sha256, compute_manifest_sha256,
};
use app::services::court_filing::mni_vault::load_verified_mni_documents;
use app::services::court_filing::{
    AttachDocumentInput, BoxFuture, CourtFiler, CourtFilerError, CourtFilingRateLimiter, CreatePackageInput,
    DisabledCloudA3Signer, FakeClock, FakeMniCertificateProvider, FilingAttachmentSpec, FilingRequest,
    FilingSubmissionResult, LiveMniTransport, MAX_MNI_RESPONSE_BYTES, ManualCourtFiler, ManualReceiptInput,
    PjeMniCourtFiler, SubmitOutcome, attach_document, await_detached_outcome, confirm_package, create_package,
    credentials, run_preflight, spawn_disconnect_safe_with_mode, submit_filing, submit_filing_detached,
};
use app::services::vault::{self, NewDocument};
use base64::Engine;
use laravel::db;
use laravel::http::client;
use laravel::testing::prelude::*;
use tokio::sync::Notify;

use super::{
    AutoFilingFixture, enroll_test_a1, fixture_with_new_case, minimal_pdf, prepare_confirmed_package, setup_fixture,
};

const MOCK_HTTPS_MNI: &str = "https://mock-pje.example.test/pje/intercomunicacao";
const NS_SOAP: &str = "http://schemas.xmlsoap.org/soap/envelope/";
const NS_SER: &str = "http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/";
const NS_TIP: &str = "http://www.cnj.jus.br/tipos-servico-intercomunicacao-2.2.2";

#[laravel::test]
async fn manual_receipt_accepts_v1_hash_secrecy_drift_and_deleted_vault_doc(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    assert_manual_accepts_v1_hash(&fx).await?;
    assert_manual_accepts_secrecy_drift_and_deleted_vault_doc(&fx).await?;
    Ok(())
}

async fn assert_manual_accepts_v1_hash(fx: &AutoFilingFixture) -> laravel::Result<()> {
    let pkg_v1 = prepare_confirmed_package(fx, &fx.lawyer, "Pacote V1").await?;
    let v1_sha = compute_package_v1_sha(&pkg_v1).await?;
    db::query!("UPDATE filing_packages SET confirmation_sha256 = {v1_sha} WHERE id = {pkg_v1.id}")
        .update()
        .await?;
    let reloaded = FilingPackage::find_or_fail(pkg_v1.id).await?;
    let receipt = ManualReceiptInput {
        protocol_number: "PROT-V1-2026".to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_bytes: minimal_pdf(),
    };
    let SubmitOutcome::Filed { manifest_drifted, .. } = submit_filing(
        &reloaded,
        &fx.legal_case,
        &fx.lawyer,
        reloaded.revision,
        Some(receipt),
        &ManualCourtFiler,
    )
    .await?
    else {
        panic!("manual receipt must accept pre-deploy v1 confirmation hash");
    };
    assert!(!manifest_drifted);
    Ok(())
}

async fn assert_manual_accepts_secrecy_drift_and_deleted_vault_doc(fx: &AutoFilingFixture) -> laravel::Result<()> {
    let fx2 = fixture_with_new_case(fx, false).await?;
    let pkg_drift = prepare_confirmed_package(&fx2, &fx2.lawyer, "Pacote Drift").await?;
    db::query!("UPDATE legal_cases SET is_sealed = TRUE WHERE id = {fx2.legal_case.id}")
        .update()
        .await?;
    db::query!(
        "UPDATE vault_documents SET deleted_at = NOW()
         WHERE id IN (SELECT vault_document_id FROM filing_package_attachments WHERE filing_package_id = {pkg_drift.id})"
    )
    .update()
    .await?;
    let receipt2 = ManualReceiptInput {
        protocol_number: "PROT-DRIFT-2026".to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_bytes: minimal_pdf(),
    };
    let SubmitOutcome::Filed {
        package: filed2,
        manifest_drifted,
        ..
    } = submit_filing(
        &pkg_drift,
        &fx2.legal_case,
        &fx2.lawyer,
        pkg_drift.revision,
        Some(receipt2),
        &ManualCourtFiler,
    )
    .await?
    else {
        panic!("manual receipt must accept secrecy change and deleted vault doc");
    };
    assert!(manifest_drifted);
    assert_drift_audit_logged(fx2.firm.id, filed2.id).await
}

async fn compute_package_v1_sha(pkg: &FilingPackage) -> laravel::Result<String> {
    let atts = FilingPackageAttachment::query()
        .filter(FilingPackageAttachment::filing_package_id.eq(pkg.id))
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

async fn assert_drift_audit_logged(firm_id: i64, package_id: i64) -> laravel::Result<()> {
    let log = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(firm_id)
                & ActivityLog::subject_id.eq(Some(package_id))
                & ActivityLog::action.eq("filing_package.filed"),
        )
        .order_by(ActivityLog::id.desc())
        .first()
        .await?
        .expect("filed activity");
    assert_eq!(
        log.metadata["manifest_changed_since_confirmation"],
        serde_json::json!(true)
    );
    Ok(())
}

struct PausableErrFiler {
    entered: Arc<Notify>,
    release: Arc<Notify>,
}

impl CourtFiler for PausableErrFiler {
    fn channel(&self) -> &'static str {
        "pje_mni"
    }

    fn submit<'a>(
        &'a self,
        _request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        let entered = self.entered.clone();
        let release = self.release.clone();
        Box::pin(async move {
            entered.notify_one();
            release.notified().await;
            Err(CourtFilerError::handoff("connection_lost_after_submit"))
        })
    }
}

#[laravel::test]
async fn detached_task_handles_error_panic_and_background_mode(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    assert_detached_error_after_disconnect(&fx).await?;
    assert_detached_panic_message().await?;
    assert_background_mode_runs().await
}

async fn assert_detached_error_after_disconnect(fx: &AutoFilingFixture) -> laravel::Result<()> {
    let pkg = prepare_confirmed_package(fx, &fx.lawyer, "Detached Err").await?;
    let (entered, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let filer: Arc<dyn CourtFiler> = Arc::new(PausableErrFiler {
        entered: entered.clone(),
        release: release.clone(),
    });
    let mut fut = Box::pin(submit_filing_detached(
        pkg.clone(),
        fx.legal_case.clone(),
        fx.lawyer.clone(),
        pkg.revision,
        None,
        filer,
    ));
    tokio::select! {
        _ = &mut fut => panic!("finished before release"),
        _ = entered.notified() => {}
    }
    drop(fut);
    release.notify_one();
    let updated = wait_for_handoff(pkg.id).await?;
    assert_eq!(updated.status, "handoff_required");
    assert!(updated.handoff_requires_court_check);
    Ok(())
}

async fn wait_for_handoff(package_id: i64) -> laravel::Result<FilingPackage> {
    for _ in 0..50 {
        let pkg = FilingPackage::find_or_fail(package_id).await?;
        if pkg.status == "handoff_required" {
            return Ok(pkg);
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    FilingPackage::find_or_fail(package_id).await
}

/// Cranelift builds ship without unwinding (`docs/dev-builds.md`, rustc_codegen_cranelift#1567),
/// so we directly exercise the dropped-sender (`RecvError`) branch produced when a spawned task
/// panics or terminates abruptly under LLVM release builds.
async fn assert_detached_panic_message() -> laravel::Result<()> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    drop(tx);
    let err = await_detached_outcome(42, rx)
        .await
        .err()
        .expect("dropped sender must return 500 error");
    let msg = err.to_string();
    assert!(msg.contains("pode ter sido protocolada no tribunal"), "{msg}");
    assert!(
        msg.contains("confira nos autos antes de tentar enviar novamente"),
        "{msg}"
    );
    Ok(())
}

async fn assert_background_mode_runs() -> laravel::Result<()> {
    let done = Arc::new(AtomicBool::new(false));
    let notify = Arc::new(Notify::new());
    let (d2, n2) = (done.clone(), notify.clone());
    spawn_disconnect_safe_with_mode(true, async move {
        d2.store(true, Ordering::SeqCst);
        n2.notify_one();
    })?;
    tokio::time::timeout(std::time::Duration::from_secs(2), notify.notified())
        .await
        .expect("background task finished");
    assert!(done.load(Ordering::SeqCst));
    Ok(())
}

#[laravel::test]
async fn vault_secrecy_drift_instance_drift_sigiloso_and_default_gate_order(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let filer = build_mock_filer(fx.lawyer.id, a1.id);

    assert_attachment_secrecy_changed_at_vault_load(&fx).await?;
    assert_instance_change_refused(&fx, &filer).await?;
    assert_sigiloso_without_is_sealed_succeeds(&fx, &filer).await?;
    assert_default_gate_reports_switch_or_endpoint_before_instance(&app, &fx).await
}

async fn assert_attachment_secrecy_changed_at_vault_load(fx: &AutoFilingFixture) -> laravel::Result<()> {
    let fx4 = fixture_with_new_case(fx, false).await?;
    let doc = store_pdf(&fx4, "Petição Vault Secrecy").await?;
    let req = build_vault_secrecy_request(&fx4, &doc);
    db::query!("UPDATE vault_documents SET confidentiality_level = {LEVEL_SIGILOSO} WHERE id = {doc.id}")
        .update()
        .await?;
    let err = load_verified_mni_documents(&req, None).await.err().expect("must fail");
    assert_eq!(err, CourtFilerError::validation("attachment_secrecy_changed"));
    Ok(())
}

fn build_vault_secrecy_request(fx: &AutoFilingFixture, doc: &app::models::VaultDocument) -> FilingRequest {
    let att_in = ConfirmedAttachmentInput {
        position: 1,
        role: "petition".to_string(),
        document_sha256: doc.sha256.clone(),
        size_bytes: doc.size_bytes,
        confidentiality_level: LEVEL_NORMAL.to_string(),
    };
    let manifest = compute_confirmed_manifest_sha256(
        "00012343220235020001",
        "5.02",
        "manifestacao",
        false,
        LEVEL_NORMAL,
        Some("first"),
        &[att_in],
    );
    FilingRequest {
        firm_id: fx.firm.id,
        package_id: 999,
        case_is_sealed: false,
        case_confidentiality_level: LEVEL_NORMAL.to_string(),
        case_instance: Some("first".to_string()),
        case_phase: Some("knowledge".to_string()),
        cnj_digits: "00012343220235020001".to_string(),
        court_code: "5.02".to_string(),
        court_system: "pje".to_string(),
        petition_kind: "manifestacao".to_string(),
        confirmation_sha256: manifest,
        confirmed_by_user_id: fx.lawyer.id,
        attachments: vec![single_petition_spec(doc)],
        manual_receipt: None,
    }
}

fn single_petition_spec(doc: &app::models::VaultDocument) -> FilingAttachmentSpec {
    FilingAttachmentSpec {
        vault_document_id: doc.id,
        position: 1,
        role: "petition".to_string(),
        label: "Petição Vault Secrecy".to_string(),
        is_sealed: false,
        confidentiality_level: LEVEL_NORMAL.to_string(),
        document_sha256: doc.sha256.clone(),
        size_bytes: doc.size_bytes,
        mime_type: doc.mime_type.clone(),
    }
}

async fn assert_instance_change_refused(fx: &AutoFilingFixture, filer: &PjeMniCourtFiler) -> laravel::Result<()> {
    let pkg = prepare_confirmed_package(fx, &fx.lawyer, "Instance Drift").await?;
    db::query!("UPDATE legal_cases SET instance = 'second' WHERE id = {fx.legal_case.id}")
        .update()
        .await?;
    let http = client::fake().with("*", 200);
    assert!(
        submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, filer)
            .await
            .is_err()
    );
    http.assert_nothing_sent();
    Ok(())
}

async fn assert_sigiloso_without_is_sealed_succeeds(
    fx: &AutoFilingFixture,
    filer: &PjeMniCourtFiler,
) -> laravel::Result<()> {
    let (fx_sig, pkg_sig) = prepare_sigiloso_only_package(fx).await?;
    let pdf_b64 = base64::engine::general_purpose::STANDARD.encode(minimal_pdf());
    let ok_xml = soap_reply(&format!(
        "<tip:sucesso>true</tip:sucesso><tip:protocoloRecebimento>PROT-SIG-88</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261222143948</tip:dataOperacao><tip:recibo>{pdf_b64}</tip:recibo>"
    ));
    let http2 = client::fake().with(MOCK_HTTPS_MNI, client::response().status(200).body(ok_xml));
    let out = submit_filing(
        &pkg_sig,
        &fx_sig.legal_case,
        &fx_sig.lawyer,
        pkg_sig.revision,
        None,
        filer,
    )
    .await?;
    assert!(matches!(out, SubmitOutcome::Filed { .. }));
    assert!(
        std::str::from_utf8(http2.recorded()[0].0.body())
            .unwrap()
            .contains("nivelSigilo=\"1\"")
    );
    Ok(())
}

async fn prepare_sigiloso_only_package(fx: &AutoFilingFixture) -> laravel::Result<(AutoFilingFixture, FilingPackage)> {
    let fx_sig = fixture_with_new_case(fx, false).await?;
    let doc = store_pdf(&fx_sig, "Petição Sigilosa").await?;
    let input = CreatePackageInput {
        title: "Sigiloso Only".to_string(),
        cnj_number: None,
        petition_kind: "manifestacao".to_string(),
        deadline_id: None,
        classe_processual: None,
        assunto_processual: None,
        notes: None,
        double_check_required: false,
    };
    let pkg = create_package(&fx_sig.legal_case, &fx_sig.lawyer, input).await?;
    let att = AttachDocumentInput {
        vault_document_id: doc.id,
        role: "petition".to_string(),
        label: None,
    };
    attach_document(&pkg, &fx_sig.legal_case, &fx_sig.lawyer, att).await?;
    let ready = run_preflight(&pkg, &fx_sig.lawyer).await?;
    db::query!(
        "UPDATE legal_cases SET is_sealed = FALSE, confidentiality_level = {LEVEL_SIGILOSO} WHERE id = {fx_sig.legal_case.id}"
    )
    .update()
    .await?;
    let sig_case = LegalCase::find_or_fail(fx_sig.legal_case.id).await?;
    let confirmed = confirm_package(&ready, &fx_sig.lawyer, ready.revision, true, None).await?;
    Ok((
        AutoFilingFixture {
            legal_case: sig_case,
            ..fx_sig
        },
        confirmed,
    ))
}

async fn assert_default_gate_reports_switch_or_endpoint_before_instance(
    app: &Application,
    fx: &AutoFilingFixture,
) -> laravel::Result<()> {
    let fx_off = fixture_with_new_case(fx, false).await?;
    db::query!("UPDATE legal_cases SET instance = NULL WHERE id = {fx_off.legal_case.id}")
        .update()
        .await?;
    let pkg_off = prepare_confirmed_package(&fx_off, &fx_off.lawyer, "All Courts Off").await?;
    let resp = app
        .get(format!("/erp/juridico/peticionamento/{}", pkg_off.id))
        .acting_as(&fx_off.lawyer)
        .header("X-Inertia", "true")
        .await;
    resp.assert_ok();
    let page: serde_json::Value = serde_json::from_str(&resp.text()).expect("inertia");
    let reason = page["props"]["bot_filing"]["unavailable_reason"].as_str().unwrap_or("");
    assert!(
        matches!(reason, "channel_disabled" | "endpoint_unverified"),
        "expected switch/endpoint reason before instance_unknown, got {reason}"
    );
    Ok(())
}

async fn store_pdf(fx: &AutoFilingFixture, title: &str) -> laravel::Result<app::models::VaultDocument> {
    Box::pin(vault::store_bytes(
        fx.firm.id,
        NewDocument {
            title,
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

fn soap_reply(inner: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Body>\
         <ser:entregarManifestacaoProcessualResposta xmlns:ser=\"{NS_SER}\" xmlns:tip=\"{NS_TIP}\">\
         {inner}</ser:entregarManifestacaoProcessualResposta></soap:Body></soap:Envelope>"
    )
}

fn build_mock_filer(user_id: i64, cred_id: i64) -> PjeMniCourtFiler {
    let cert_provider = Arc::new(FakeMniCertificateProvider::default());
    let transport = Arc::new(LiveMniTransport::for_mock_https_test(
        MOCK_HTTPS_MNI,
        cert_provider.clone(),
        MAX_MNI_RESPONSE_BYTES,
    ));
    PjeMniCourtFiler::new(
        user_id,
        Some(cred_id),
        transport,
        Arc::new(DisabledCloudA3Signer),
        Arc::new(CourtFilingRateLimiter::new(20, 60_000, Arc::new(FakeClock::new(100)))),
    )
    .with_cert_provider(cert_provider)
    .with_test_endpoint(MOCK_HTTPS_MNI)
}
