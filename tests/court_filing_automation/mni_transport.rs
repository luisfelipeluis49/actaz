use std::sync::Arc;

use app::models::deadline_workflow::WorkflowStatus;
use app::models::{Deadline, FilingCredential, FilingPackage, FilingProof, VaultDocument};
use app::services::court_filing::{
    AttachDocumentInput, CourtFilingRateLimiter, CreatePackageInput, DisabledCloudA3Signer, FakeClock,
    FakeMniCertificateProvider, FakeMniTransport, IcpBrasilA1CertificateProvider, LiveMniTransport,
    MAX_MNI_RESPONSE_BYTES, MNI_SOAP_ACTION, MniTransportError, PjeMniCourtFiler, SubmitOutcome, attach_document,
    confirm_package, create_package, credentials, run_preflight, submit_filing,
};
use app::services::vault::{self, NewDocument};
use base64::Engine;
use laravel::db;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;

use super::{
    AutoFilingFixture, enroll_test_a1, fixture_with_new_case, minimal_pdf, minimal_png, prepare_confirmed_package,
    setup_fixture,
};
use crate::common::certs::{TaxIdExt, TestCertSpec, generate_pfx};

const MOCK_HTTPS_MNI: &str = "https://mock-pje.example.test/pje/intercomunicacao";

#[laravel::test]
async fn live_mni_sends_multi_doc_accented_package_and_stores_filing_proof(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let deadline = create_in_progress_deadline(fx.firm.id, fx.legal_case.id).await?;

    let pdf1 = b"%PDF-1.4\n% Peticao principal com acentuacao\n%%EOF\n".to_vec();
    let pdf2 = b"%PDF-1.4\n% Procuracao ad judicia\n%%EOF\n".to_vec();
    let png3 = minimal_png();
    let pkg = prepare_multi_doc_package(&fx, deadline.id, &pdf1, &pdf2, &png3).await?;

    let receipt_pdf = b"%PDF-1.4\n% Recibo oficial MNI\n%%EOF\n".to_vec();
    let http = client::fake().with(
        MOCK_HTTPS_MNI,
        client::response()
            .status(200)
            .header("content-type", "text/xml; charset=utf-8")
            .body(mni_success_xml("MNI-2026-778899", "20261222143948", &receipt_pdf)),
    );
    let filer = build_mock_live_filer(fx.lawyer.id, a1.id, MAX_MNI_RESPONSE_BYTES);
    let outcome = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?;

    assert_multi_doc_filed(deadline.id, outcome, &receipt_pdf).await?;
    assert_sent_soap_payload(&http, &pdf1, &pdf2, &png3);
    Ok(())
}

#[laravel::test]
async fn real_icp_brasil_a1_cert_signs_cms_and_sets_manifestante_on_sealed_case(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(true).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let pfx = generate_ecpf_pfx("12345678901", "A1RealPin#2026");
    let a1 = enroll_real_a1(&firm, &fx.lawyer, &pfx.pfx_bytes, "A1RealPin#2026").await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Petição Sigilosa com e-CPF A1").await?;

    let http = client::fake().with(
        MOCK_HTTPS_MNI,
        client::response()
            .status(200)
            .body(mni_success_xml("MNI-A1-REAL-01", "20261222150000", &minimal_pdf())),
    );
    let filer = build_real_a1_live_filer(fx.lawyer.id, a1.id);
    let outcome = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?;
    assert!(matches!(outcome, SubmitOutcome::Filed { .. }));

    http.assert_sent_count(1);
    let recorded = http.recorded();
    let xml = std::str::from_utf8(recorded[0].0.body()).expect("utf8");
    assert!(xml.contains("<tip:idManifestante>12345678901</tip:idManifestante>"));
    assert!(!xml.contains("<tip:senhaManifestante>"));
    assert!(xml.contains("nivelSigilo=\"1\""));
    assert!(xml.contains("BEGIN CERTIFICATE-----"));
    assert!(xml.contains("algoritmoHash=\"SHA-256\""));
    assert!(!xml.contains("A1RealPin#2026"));
    Ok(())
}

#[laravel::test]
async fn wrong_a1_pin_aborts_before_sending_any_bytes(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let pfx = generate_ecpf_pfx("12345678901", "PinCorreto#2026");
    let a1 = enroll_real_a1(&firm, &fx.lawyer, &pfx.pfx_bytes, "PinCorreto#2026").await?;
    // Simulate a legacy credential whose stored PIN no longer unlocks the PFX at send time.
    let (dek, _) = credentials::unwrap_dek(firm.id, a1.id, fx.lawyer.id, a1.wrapped_dek.as_deref().unwrap())?;
    let wrong_pin_ct = credentials::encrypt_field(
        &dek,
        &credentials::crypto::aad(firm.id, a1.id, fx.lawyer.id, credentials::crypto::PURPOSE_A1_PIN),
        b"PinErrado#2026",
    )?;
    db::query!("UPDATE filing_credentials SET pin_ciphertext = {wrong_pin_ct} WHERE id = {a1.id}")
        .update()
        .await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote PIN Errado").await?;

    let http = client::fake().with("*", 200);
    let filer = build_real_a1_live_filer(fx.lawyer.id, a1.id);
    let out = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?;
    let SubmitOutcome::Failed { error_code, .. } = out else {
        panic!("expected pre-send Failed on wrong A1 PIN");
    };
    assert_eq!(error_code, "a1_wrong_pin");
    http.assert_nothing_sent();
    Ok(())
}

#[laravel::test]
async fn wrong_attachment_hash_aborts_before_sending_any_bytes(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Hash Adulterado").await?;

    db::query!(
        "UPDATE vault_documents SET sha256 = '0000000000000000000000000000000000000000000000000000000000000000'
         WHERE firm_id = {fx.firm.id}
           AND id IN (SELECT vault_document_id FROM filing_package_attachments WHERE filing_package_id = {pkg.id})"
    )
    .update()
    .await?;

    let http = client::fake().with("*", 200);
    let filer = build_mock_live_filer(fx.lawyer.id, a1.id, MAX_MNI_RESPONSE_BYTES);
    let outcome = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?;
    let SubmitOutcome::Failed { error_code, .. } = outcome else {
        panic!("expected pre-send Failed on wrong hash");
    };
    assert_eq!(error_code, "attachment_hash_mismatch");
    http.assert_nothing_sent();
    Ok(())
}

#[laravel::test]
async fn soap_fault_missing_protocol_huge_reply_and_blocks_all_handoff(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;

    let fault_xml = "<soapenv:Envelope xmlns:soapenv=\"http://schemas.xmlsoap.org/soap/envelope/\">\
        <soapenv:Body><soapenv:Fault><faultcode>soap:Server</faultcode><faultstring>Erro interno</faultstring>\
        </soapenv:Fault></soapenv:Body></soapenv:Envelope>";
    assert_live_handoff(&fx, a1.id, 500, fault_xml, MAX_MNI_RESPONSE_BYTES, "mni_soap_fault").await?;

    let missing_proto = mni_success_xml("   ", "20261222143948", &minimal_pdf());
    assert_live_handoff(
        &fx,
        a1.id,
        200,
        &missing_proto,
        MAX_MNI_RESPONSE_BYTES,
        "missing_protocol_number",
    )
    .await?;

    let huge_body = "x".repeat(4096);
    assert_live_handoff(&fx, a1.id, 200, &huge_body, 1024, "court_reply_too_large").await?;
    assert_live_handoff(&fx, a1.id, 302, "", MAX_MNI_RESPONSE_BYTES, "captcha_or_block").await?;
    assert_live_handoff(&fx, a1.id, 403, "blocked", MAX_MNI_RESPONSE_BYTES, "captcha_or_block").await?;
    assert_live_handoff(&fx, a1.id, 429, "slow", MAX_MNI_RESPONSE_BYTES, "court_rate_limited").await?;
    Ok(())
}

#[laravel::test]
async fn connection_lost_hands_off_without_retry(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Queda Conexao").await?;

    let http = client::fake().with(MOCK_HTTPS_MNI, client::failed_connection());
    let filer = build_mock_live_filer(fx.lawyer.id, a1.id, MAX_MNI_RESPONSE_BYTES);
    let out = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?;
    assert!(matches!(
        out,
        SubmitOutcome::HandoffRequired { ref error_code, .. } if error_code == "connection_lost_after_submit"
    ));
    http.assert_sent_count(1);
    Ok(())
}

#[laravel::test]
async fn timeout_after_submit_and_duplicate_click_only_send_once(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Clique Duplo").await?;

    let transport = Arc::new(FakeMniTransport::fail(MniTransportError::TimeoutAfterSubmit));
    let filer = PjeMniCourtFiler::new(
        fx.lawyer.id,
        Some(a1.id),
        transport.clone(),
        Arc::new(DisabledCloudA3Signer),
        limiter(),
    )
    .with_cert_provider(Arc::new(FakeMniCertificateProvider::default()))
    .with_test_endpoint(MOCK_HTTPS_MNI);

    let first = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?;
    assert!(matches!(first, SubmitOutcome::HandoffRequired { .. }));
    let second = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await;
    assert!(second.is_err(), "duplicate click with stale revision must be rejected");
    assert_eq!(transport.recorded_calls().len(), 1);
    Ok(())
}

async fn assert_live_handoff(
    fx: &AutoFilingFixture,
    cred_id: i64,
    status: u16,
    body: &str,
    max_bytes: usize,
    expected_code: &str,
) -> laravel::Result<()> {
    let case_fx = fixture_with_new_case(fx, false).await?;
    let pkg = prepare_confirmed_package(&case_fx, &case_fx.lawyer, expected_code).await?;
    let http = client::fake().with(MOCK_HTTPS_MNI, client::response().status(status).body(body.to_string()));
    let filer = build_mock_live_filer(case_fx.lawyer.id, cred_id, max_bytes);
    let out = submit_filing(&pkg, &case_fx.legal_case, &case_fx.lawyer, pkg.revision, None, &filer).await?;
    let SubmitOutcome::HandoffRequired {
        package, error_code, ..
    } = out
    else {
        panic!("expected HandoffRequired({expected_code})");
    };
    assert_eq!(error_code, expected_code);
    assert_eq!(package.status, "handoff_required");
    http.assert_sent_count(1);
    Ok(())
}

async fn prepare_multi_doc_package(
    fx: &AutoFilingFixture,
    deadline_id: i64,
    pdf1: &[u8],
    pdf2: &[u8],
    png3: &[u8],
) -> laravel::Result<FilingPackage> {
    let d1 = store_doc(fx, "Petição Inicial — Ação nº 1º/2026", "petition", pdf1).await?;
    let d2 = store_doc(
        fx,
        "Procuração \"Ad Judicia\" & Substabelecimento",
        "power_of_attorney",
        pdf2,
    )
    .await?;
    let d3 = store_doc(fx, "Comprovante <cópia> residência", "evidence", png3).await?;
    let pkg = create_deadline_package(fx, deadline_id).await?;
    for (doc_id, role) in [(d1.id, "petition"), (d2.id, "procuracao"), (d3.id, "evidence")] {
        let input = AttachDocumentInput {
            vault_document_id: doc_id,
            role: role.to_string(),
            label: None,
        };
        attach_document(&pkg, &fx.legal_case, &fx.lawyer, input).await?;
    }
    let ready = run_preflight(&pkg, &fx.lawyer).await?;
    confirm_package(&ready, &fx.lawyer, ready.revision, true, None).await
}

async fn create_deadline_package(fx: &AutoFilingFixture, deadline_id: i64) -> laravel::Result<FilingPackage> {
    create_package(
        &fx.legal_case,
        &fx.lawyer,
        CreatePackageInput {
            title: "Pacote Multidocumento PJe".to_string(),
            cnj_number: None,
            petition_kind: "manifestacao".to_string(),
            deadline_id: Some(deadline_id),
            classe_processual: None,
            assunto_processual: None,
            notes: None,
            double_check_required: false,
        },
    )
    .await
}

async fn assert_multi_doc_filed(deadline_id: i64, outcome: SubmitOutcome, receipt_pdf: &[u8]) -> laravel::Result<()> {
    let SubmitOutcome::Filed {
        package,
        filing_proof_id,
        receipt_vault_document_id,
        ..
    } = outcome
    else {
        panic!("expected Filed");
    };
    assert_eq!(package.status, "filed");
    assert_eq!(package.protocol_number_text().as_deref(), Some("MNI-2026-778899"));
    let proof = FilingProof::find_or_fail(filing_proof_id.expect("proof")).await?;
    assert_eq!(proof.protocol_number_text()?, "MNI-2026-778899");
    let receipt_doc = VaultDocument::find_or_fail(receipt_vault_document_id.expect("vault receipt")).await?;
    assert_eq!(vault::contents(&receipt_doc).await?, receipt_pdf);
    assert_eq!(
        Deadline::find_or_fail(deadline_id).await?.workflow(),
        WorkflowStatus::Filed
    );
    Ok(())
}

fn assert_sent_soap_payload(http: &client::HttpFake, pdf1: &[u8], pdf2: &[u8], png3: &[u8]) {
    http.assert_sent_count(1);
    let recorded = http.recorded();
    let req = &recorded[0].0;
    assert_eq!(req.header("soapaction"), Some(MNI_SOAP_ACTION));
    let xml = std::str::from_utf8(req.body()).expect("utf8");
    assert!(xml.contains("http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/"));
    assert!(xml.contains("http://www.cnj.jus.br/tipos-servico-intercomunicacao-2.2.2"));
    assert!(xml.contains("http://www.cnj.jus.br/intercomunicacao-2.2.2"));
    assert!(xml.contains("<tip:numeroProcesso>00012343220235020001</tip:numeroProcesso>"));
    assert!(xml.contains("Petição Inicial — Ação nº 1º/2026"));
    assert!(xml.contains("Procuração &quot;Ad Judicia&quot; &amp; Substabelecimento"));
    assert!(xml.contains("Comprovante &lt;cópia&gt; residência"));
    for raw in [pdf1, pdf2, png3] {
        let b64 = base64::engine::general_purpose::STANDARD.encode(raw);
        assert!(xml.contains(&format!("<inter:conteudo>{b64}</inter:conteudo>")));
    }
    assert!(xml.contains("<inter:assinatura "));
    assert!(xml.contains("<tip:dataEnvio>"));
}

fn build_mock_live_filer(user_id: i64, cred_id: i64, max_response_bytes: usize) -> PjeMniCourtFiler {
    let cert_provider = Arc::new(FakeMniCertificateProvider::default());
    let transport = Arc::new(LiveMniTransport::for_mock_https_test(
        MOCK_HTTPS_MNI,
        cert_provider.clone(),
        max_response_bytes,
    ));
    PjeMniCourtFiler::new(
        user_id,
        Some(cred_id),
        transport,
        Arc::new(DisabledCloudA3Signer),
        limiter(),
    )
    .with_cert_provider(cert_provider)
    .with_test_endpoint(MOCK_HTTPS_MNI)
}

fn build_real_a1_live_filer(user_id: i64, cred_id: i64) -> PjeMniCourtFiler {
    let cert_provider = Arc::new(IcpBrasilA1CertificateProvider);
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
        limiter(),
    )
    .with_cert_provider(cert_provider)
    .with_test_endpoint(MOCK_HTTPS_MNI)
}

fn generate_ecpf_pfx(cpf: &str, password: &str) -> crate::common::certs::GeneratedPfx {
    generate_pfx(TestCertSpec {
        common_name: "ADVOGADO TESTE MODELO:12345678901",
        tax_id_ext: Some(TaxIdExt::Cpf(cpf)),
        not_before: (2026, 1, 1),
        not_after: (2028, 12, 31),
        is_ca: false,
        digital_signature: true,
        legacy_pbes1: false,
        password,
    })
}

async fn enroll_real_a1(
    firm: &app::models::Firm,
    lawyer: &app::models::User,
    pfx_bytes: &[u8],
    pin: &str,
) -> laravel::Result<FilingCredential> {
    super::put_cpf_on_file(firm.id, lawyer.id, "12345678901").await?;
    credentials::enroll_a1_certificate(
        firm,
        lawyer,
        credentials::EnrollA1Input {
            label: "e-CPF A1 Teste Real".to_string(),
            oab_masked: Some("SP ***001".to_string()),
            pfx_bytes: credentials::SecretBytes::new(pfx_bytes.to_vec()),
            pin: credentials::SecretBytes::from_string(pin.to_string()),
            consent_accepted: true,
            consent_version: "2026-12-v1".to_string(),
            confirmed_fingerprint: None,
        },
    )
    .await
}

fn mni_success_xml(protocol: &str, data_operacao: &str, receipt_pdf: &[u8]) -> String {
    let recibo = base64::engine::general_purpose::STANDARD.encode(receipt_pdf);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <soapenv:Envelope xmlns:soapenv=\"http://schemas.xmlsoap.org/soap/envelope/\">\
         <soapenv:Body>\
         <ser:entregarManifestacaoProcessualResposta \
           xmlns:ser=\"http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/\" \
           xmlns:tip=\"http://www.cnj.jus.br/tipos-servico-intercomunicacao-2.2.2\">\
         <tip:sucesso>true</tip:sucesso>\
         <tip:mensagem>Manifestação protocolada com sucesso.</tip:mensagem>\
         <tip:protocoloRecebimento>{protocol}</tip:protocoloRecebimento>\
         <tip:dataOperacao>{data_operacao}</tip:dataOperacao>\
         <tip:recibo>{recibo}</tip:recibo>\
         </ser:entregarManifestacaoProcessualResposta>\
         </soapenv:Body></soapenv:Envelope>"
    )
}

async fn store_doc(
    fx: &AutoFilingFixture,
    title: &str,
    kind: &str,
    bytes: &[u8],
) -> laravel::Result<app::models::VaultDocument> {
    Box::pin(vault::store_bytes(
        fx.firm.id,
        NewDocument {
            title,
            kind,
            legal_case_id: Some(fx.legal_case.id),
            contact_id: None,
            uploaded_by_id: Some(fx.lawyer.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: false,
        },
        bytes.to_vec(),
    ))
    .await
}

async fn create_in_progress_deadline(firm_id: i64, case_id: i64) -> laravel::Result<Deadline> {
    create!(Deadline::factory() {
        firm_id: firm_id,
        legal_case_id: case_id,
        title: "Prazo PJe MNI".to_string(),
        soft_deadline: civil::date(2026, 12, 26),
        fatal_deadline: civil::date(2026, 12, 28),
        workflow_status: Some(WorkflowStatus::InProgress),
    })
    .await
}

fn limiter() -> Arc<CourtFilingRateLimiter> {
    Arc::new(CourtFilingRateLimiter::new(20, 60_000, Arc::new(FakeClock::new(100))))
}
