//! Pre-launch hardening tests (#457 part a):
//! 3. Send exactly what was confirmed (`peticao_inicial` refused, petition first with linked
//!    attachments regardless of attach order, current case & document secrecy checked inside
//!    claim, PEM newlines preserved in XML attribute, illegal XML control chars stripped).
//! 4. Firm A1 opt-in re-checked inside claim.
//! 5. Court instance & appeal gate visible on page before confirmation and enforced at send.

use std::sync::Arc;

use app::models::{FilingCredential, FilingPackage, Firm, LEVEL_NORMAL, LEVEL_SIGILOSO, LegalCase};
use app::services::court_filing::{
    AttachDocumentInput, ChannelCapabilities, ChannelCapabilitySource, CourtFiler, CourtFilingRateLimiter,
    CreatePackageInput, DisabledCloudA3Signer, FakeClock, FakeMniCertificateProvider, FilingRequest,
    IcpBrasilA1CertificateProvider, LiveMniTransport, MAX_MNI_RESPONSE_BYTES, PjeMniCourtFiler, SubmitOutcome,
    attach_document, confirm_package, create_package, credentials, run_preflight, submit_filing,
};
use app::services::vault::{self, NewDocument};
use base64::Engine;
use laravel::db;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{
    AutoFilingFixture, enroll_test_a1, fixture_with_new_case, minimal_pdf, minimal_png, prepare_confirmed_package,
    setup_fixture,
};
use crate::common::certs::{TaxIdExt, TestCertSpec, generate_pfx};

const MOCK_HTTPS_MNI: &str = "https://mock-pje.example.test/pje/intercomunicacao";

struct MniReadyCaps;

impl ChannelCapabilitySource for MniReadyCaps {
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
async fn petition_sent_first_with_linked_attachments_pem_newlines_and_clean_xml(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_real_ecpf(&firm, &fx.lawyer).await?;
    let confirmed = prepare_reversed_attachment_package(&fx).await?;

    let http = client::fake().with(
        MOCK_HTTPS_MNI,
        client::response()
            .status(200)
            .body(mni_success_xml("MNI-ORDER-01", &minimal_pdf())),
    );
    let filer = build_filer(fx.lawyer.id, a1.id, Arc::new(IcpBrasilA1CertificateProvider));
    let out = submit_filing(&confirmed, &fx.legal_case, &fx.lawyer, confirmed.revision, None, &filer).await?;
    assert!(matches!(out, SubmitOutcome::Filed { .. }));

    let recorded = http.recorded();
    let xml = std::str::from_utf8(recorded[0].0.body()).expect("utf8");
    assert_petition_first_pem_and_clean_xml(xml);
    Ok(())
}

fn assert_petition_first_pem_and_clean_xml(xml: &str) {
    assert!(xml.contains("&#10;"), "PEM line breaks must be numeric-escaped");
    let parsed = roxmltree::Document::parse(xml).expect("well-formed XML after stripping control chars");
    let docs: Vec<_> = parsed
        .descendants()
        .filter(|n| n.tag_name().name() == "documento")
        .collect();
    assert_eq!(docs.len(), 3);
    assert_eq!(docs[0].attribute("tipoDocumento"), Some("37"));
    assert_eq!(docs[0].attribute("idDocumento"), Some("1"));
    assert_eq!(docs[0].attribute("idDocumentoVinculado"), None);
    assert_eq!(docs[0].attribute("descricao"), Some("Petição Principal"));
    assert_eq!(docs[1].attribute("tipoDocumento"), Some("99"));
    assert_eq!(docs[1].attribute("idDocumento"), Some("2"));
    assert_eq!(docs[1].attribute("idDocumentoVinculado"), Some("1"));
    assert_eq!(docs[1].attribute("descricao"), Some("Procuração Ad Judicia"));
    assert_eq!(docs[2].attribute("tipoDocumento"), Some("14519"));
    assert_eq!(docs[2].attribute("idDocumento"), Some("3"));
    assert_eq!(docs[2].attribute("idDocumentoVinculado"), Some("1"));
    assert_eq!(docs[2].attribute("descricao"), Some("Comprovante"));

    let sig = parsed
        .descendants()
        .find(|n| n.tag_name().name() == "assinatura")
        .unwrap();
    let chain = sig.attribute("cadeiaCertificado").expect("cadeiaCertificado");
    assert!(chain.contains("-----BEGIN CERTIFICATE-----\n"));
    assert!(chain.contains("\n-----END CERTIFICATE-----\n"));
}

#[laravel::test]
async fn secrecy_change_after_confirm_is_refused_and_claim_reads_fresh_case_sealing(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let filer = build_mock_filer(fx.lawyer.id, a1.id);

    assert_doc_secrecy_change_refused(&fx, &filer).await?;
    assert_case_secrecy_change_refused(&fx, &filer).await?;
    assert_fresh_sealed_case_read_inside_claim(&fx, &filer).await?;
    Ok(())
}

async fn assert_doc_secrecy_change_refused(fx: &AutoFilingFixture, filer: &PjeMniCourtFiler) -> laravel::Result<()> {
    let pkg = prepare_confirmed_package(fx, &fx.lawyer, "Pacote Sigilo Doc").await?;
    db::query!(
        "UPDATE vault_documents SET confidentiality_level = {LEVEL_SIGILOSO}
         WHERE firm_id = {fx.firm.id}
           AND id IN (SELECT vault_document_id FROM filing_package_attachments WHERE filing_package_id = {pkg.id})"
    )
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

async fn assert_case_secrecy_change_refused(fx: &AutoFilingFixture, filer: &PjeMniCourtFiler) -> laravel::Result<()> {
    let fx2 = fixture_with_new_case(fx, false).await?;
    let pkg = prepare_confirmed_package(&fx2, &fx2.lawyer, "Pacote Sigilo Processo").await?;
    db::query!("UPDATE legal_cases SET is_sealed = TRUE WHERE firm_id = {fx2.firm.id} AND id = {fx2.legal_case.id}")
        .update()
        .await?;
    let http = client::fake().with("*", 200);
    assert!(
        submit_filing(&pkg, &fx2.legal_case, &fx2.lawyer, pkg.revision, None, filer)
            .await
            .is_err()
    );
    http.assert_nothing_sent();
    Ok(())
}

/// Attaches a normal document while the case is STILL UNSEALED (so `sealed_label_encrypted` is
/// `None`), seals the case in DB before confirm, then passes a stale `is_sealed = false` struct
/// to `submit_filing` — proving the claim reads fresh `legal_cases.is_sealed` from DB.
async fn assert_fresh_sealed_case_read_inside_claim(
    fx: &AutoFilingFixture,
    filer: &PjeMniCourtFiler,
) -> laravel::Result<()> {
    let (fx3, confirmed) = prepare_sealed_after_attach_package(fx).await?;
    let mut stale_case = fx3.legal_case.clone();
    stale_case.is_sealed = false;
    let http = client::fake().with(
        MOCK_HTTPS_MNI,
        client::response()
            .status(200)
            .body(mni_success_xml("MNI-SEALED-FRESH-1", &minimal_pdf())),
    );
    let out = submit_filing(&confirmed, &stale_case, &fx3.lawyer, confirmed.revision, None, filer).await?;
    assert!(matches!(out, SubmitOutcome::Filed { .. }));
    let recorded = http.recorded();
    let xml = std::str::from_utf8(recorded[0].0.body()).expect("utf8");
    assert!(
        xml.contains("nivelSigilo=\"1\""),
        "must read fresh is_sealed inside claim even when attachment has no sealed_label_encrypted"
    );
    Ok(())
}

async fn prepare_sealed_after_attach_package(
    fx: &AutoFilingFixture,
) -> laravel::Result<(AutoFilingFixture, FilingPackage)> {
    let fx3 = fixture_with_new_case(fx, false).await?;
    let doc = store_doc(&fx3, "Petição Normal", "petition", &minimal_pdf()).await?;
    let pkg = create_manifestacao(&fx3, "manifestacao").await?;
    let input = AttachDocumentInput {
        vault_document_id: doc.id,
        role: "petition".to_string(),
        label: None,
    };
    attach_document(&pkg, &fx3.legal_case, &fx3.lawyer, input).await?;
    db::query!("UPDATE legal_cases SET is_sealed = TRUE WHERE firm_id = {fx3.firm.id} AND id = {fx3.legal_case.id}")
        .update()
        .await?;
    let ready = run_preflight(&pkg, &fx3.lawyer).await?;
    let confirmed = confirm_package(&ready, &fx3.lawyer, ready.revision, true, None).await?;
    Ok((fx3, confirmed))
}

#[laravel::test]
async fn firm_a1_opt_in_disabled_is_refused_inside_claim(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Opt-In Revogado").await?;

    credentials::set_firm_a1_custody(&firm, &fx.admin, false, false).await?;

    let http = client::fake().with("*", 200);
    let filer = build_mock_filer(fx.lawyer.id, a1.id);
    let err = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await;
    assert!(err.is_err(), "disabled firm A1 opt-in must be refused inside claim");
    http.assert_nothing_sent();
    Ok(())
}

#[laravel::test]
async fn initial_petition_unknown_instance_and_appeal_refused_before_confirm_and_at_send(
    app: Application,
) -> laravel::Result<()> {
    app.swap_as(Arc::new(MniReadyCaps) as Arc<dyn ChannelCapabilitySource>);
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;

    let ok_pkg = create_manifestacao(&fx, "manifestacao").await?;
    let ok_show = inertia_show(&app, &fx.lawyer, ok_pkg.id).await;
    assert_eq!(ok_show["props"]["bot_filing"]["available_channels"], json!(["pje_mni"]));

    let refused = [
        (
            "peticao_inicial",
            Some("first"),
            None,
            "initial_petition_unsupported",
            "petition_kind",
        ),
        ("manifestacao", None, None, "instance_unknown", "instance"),
        ("recurso", Some("second"), Some("appeal"), "case_on_appeal", "instance"),
        ("recurso", Some("first"), Some("appeal"), "case_on_appeal", "instance"),
    ];
    for (kind, instance, phase, reason, field) in refused {
        assert_target_refused(&app, &fx, a1.id, kind, (instance, phase), reason, field).await?;
    }
    Ok(())
}

async fn assert_target_refused(
    app: &Application,
    fx: &AutoFilingFixture,
    cred_id: i64,
    kind: &str,
    (instance, phase): (Option<&str>, Option<&str>),
    expected_reason: &str,
    expected_field: &str,
) -> laravel::Result<()> {
    let cfx = fixture_with_new_case(fx, false).await?;
    db::query!("UPDATE legal_cases SET instance = {instance}, phase = {phase} WHERE id = {cfx.legal_case.id}")
        .update()
        .await?;
    let pkg = create_manifestacao(&cfx, kind).await?;
    let show = inertia_show(app, &cfx.lawyer, pkg.id).await;
    assert_eq!(show["props"]["bot_filing"]["available_channels"], json!([]));
    assert_eq!(
        show["props"]["bot_filing"]["unavailable_reason"],
        json!(expected_reason)
    );
    let confirmed = attach_preflight_confirm(&cfx, &pkg).await?;
    let resp = post_bot(app, &cfx.lawyer, confirmed.id, cred_id, confirmed.revision).await;
    resp.assert_status(422);
    assert!(resp.text().contains(expected_field));
    assert_target_refused_directly(&cfx, &confirmed, cred_id, kind, instance, phase, expected_reason).await
}

async fn assert_target_refused_directly(
    cfx: &AutoFilingFixture,
    confirmed: &FilingPackage,
    cred_id: i64,
    kind: &str,
    instance: Option<&str>,
    phase: Option<&str>,
    expected_reason: &str,
) -> laravel::Result<()> {
    let filer = build_mock_filer(cfx.lawyer.id, cred_id);
    let fresh_case = LegalCase::find_or_fail(cfx.legal_case.id).await?;
    let http = client::fake().with("*", 200);
    assert!(
        submit_filing(confirmed, &fresh_case, &cfx.lawyer, confirmed.revision, None, &filer)
            .await
            .is_err(),
        "claim transaction must directly refuse {expected_reason}"
    );
    let raw_req = raw_target_request(cfx, confirmed.id, kind, instance, phase);
    let filer_err = filer.submit(&raw_req).await.expect_err("filer must directly refuse");
    assert_eq!(filer_err.code, expected_reason);
    http.assert_nothing_sent();
    Ok(())
}

fn raw_target_request(
    fx: &AutoFilingFixture,
    package_id: i64,
    kind: &str,
    instance: Option<&str>,
    phase: Option<&str>,
) -> FilingRequest {
    FilingRequest {
        firm_id: fx.firm.id,
        package_id,
        legal_case_id: fx.legal_case.id,
        case_is_sealed: false,
        case_confidentiality_level: LEVEL_NORMAL.to_string(),
        case_instance: instance.map(str::to_string),
        case_phase: phase.map(str::to_string),
        cnj_digits: "00012343220235020001".to_string(),
        court_code: "5.02".to_string(),
        court_system: "pje".to_string(),
        petition_kind: kind.to_string(),
        confirmation_sha256: "0".repeat(64),
        confirmed_by_user_id: fx.lawyer.id,
        attachments: Vec::new(),
        manual_receipt: None,
    }
}

async fn enroll_real_ecpf(firm: &Firm, lawyer: &app::models::User) -> laravel::Result<FilingCredential> {
    super::put_cpf_on_file(firm.id, lawyer.id, "12345678901").await?;
    let pfx = generate_pfx(TestCertSpec {
        common_name: "ADVOGADO TESTE:12345678901",
        tax_id_ext: Some(TaxIdExt::Cpf("12345678901")),
        not_before: (2026, 1, 1),
        not_after: (2028, 12, 31),
        is_ca: false,
        digital_signature: true,
        legacy_pbes1: false,
        password: "PinNewlines#2026",
    });
    credentials::enroll_a1_certificate(
        firm,
        lawyer,
        credentials::EnrollA1Input {
            label: "e-CPF A1 Teste".to_string(),
            oab_masked: Some("SP ***001".to_string()),
            pfx_bytes: credentials::SecretBytes::new(pfx.pfx_bytes),
            pin: credentials::SecretBytes::from_string("PinNewlines#2026".to_string()),
            consent_accepted: true,
            consent_version: "2026-12-v1".to_string(),
            confirmed_fingerprint: None,
        },
    )
    .await
}

async fn prepare_reversed_attachment_package(fx: &AutoFilingFixture) -> laravel::Result<FilingPackage> {
    let d_proc = store_doc(fx, "Procuração\x0C Ad\x0B Judicia", "power_of_attorney", &minimal_pdf()).await?;
    let d_ev = store_doc(fx, "Comprovante\x1F", "evidence", &minimal_png()).await?;
    let d_pet = store_doc(fx, "Petição\x07 Principal", "petition", &minimal_pdf()).await?;
    let pkg = create_manifestacao(fx, "manifestacao").await?;
    for (doc_id, role) in [(d_proc.id, "procuracao"), (d_ev.id, "evidence"), (d_pet.id, "petition")] {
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

async fn inertia_show(app: &Application, user: &app::models::User, pkg_id: i64) -> serde_json::Value {
    let resp = app
        .get(format!("/erp/juridico/peticionamento/{pkg_id}"))
        .acting_as(user)
        .header("X-Inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .await;
    resp.assert_ok();
    serde_json::from_str(&resp.text()).expect("inertia json")
}

async fn post_bot(
    app: &Application,
    user: &app::models::User,
    pkg_id: i64,
    cred_id: i64,
    revision: i64,
) -> laravel::testing::TestResponse {
    app.post(format!("/erp/juridico/peticionamento/{pkg_id}/protocolar-bot"))
        .acting_as(user)
        .json(json!({ "channel": "pje_mni", "credential_id": cred_id, "revision": revision }))
        .await
}

async fn create_manifestacao(fx: &AutoFilingFixture, kind: &str) -> laravel::Result<FilingPackage> {
    create_package(
        &fx.legal_case,
        &fx.lawyer,
        CreatePackageInput {
            title: format!("Pacote {kind}"),
            cnj_number: None,
            petition_kind: kind.to_string(),
            deadline_id: None,
            classe_processual: None,
            assunto_processual: None,
            notes: None,
            double_check_required: false,
        },
    )
    .await
}

async fn attach_preflight_confirm(fx: &AutoFilingFixture, pkg: &FilingPackage) -> laravel::Result<FilingPackage> {
    let doc = store_doc(fx, "Petição", "petition", &minimal_pdf()).await?;
    attach_document(
        pkg,
        &fx.legal_case,
        &fx.lawyer,
        AttachDocumentInput {
            vault_document_id: doc.id,
            role: "petition".to_string(),
            label: None,
        },
    )
    .await?;
    let ready = run_preflight(pkg, &fx.lawyer).await?;
    confirm_package(&ready, &fx.lawyer, ready.revision, true, None).await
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

fn build_filer(
    user_id: i64,
    cred_id: i64,
    cert_provider: Arc<dyn app::services::court_filing::MniCertificateProvider>,
) -> PjeMniCourtFiler {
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

fn build_mock_filer(user_id: i64, cred_id: i64) -> PjeMniCourtFiler {
    build_filer(user_id, cred_id, Arc::new(FakeMniCertificateProvider::default()))
}

fn mni_success_xml(protocol: &str, receipt_pdf: &[u8]) -> String {
    let recibo = base64::engine::general_purpose::STANDARD.encode(receipt_pdf);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <soapenv:Envelope xmlns:soapenv=\"http://schemas.xmlsoap.org/soap/envelope/\">\
         <soapenv:Body>\
         <ser:entregarManifestacaoProcessualResposta \
           xmlns:ser=\"http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/\" \
           xmlns:tip=\"http://www.cnj.jus.br/tipos-servico-intercomunicacao-2.2.2\">\
         <tip:sucesso>true</tip:sucesso>\
         <tip:mensagem>OK</tip:mensagem>\
         <tip:protocoloRecebimento>{protocol}</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261222143948</tip:dataOperacao>\
         <tip:recibo>{recibo}</tip:recibo>\
         </ser:entregarManifestacaoProcessualResposta>\
         </soapenv:Body></soapenv:Envelope>"
    )
}
