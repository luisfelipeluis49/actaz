//! Pre-launch hardening tests (#457 part a):
//! 1. Never lose what the court answered (protocol preserved on every handoff, MTOM, ISO-8859-1,
//!    numeric entities, balanced/unique/namespace/depth validation).
//! 2. Disconnect-safe detached send (dropping caller future mid-send still records the reply).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::{FilingPackage, VaultDocument};
use app::services::court_filing::{
    BoxFuture, CourtFiler, CourtFilerError, CourtFilingRateLimiter, DisabledCloudA3Signer, FakeClock,
    FakeMniCertificateProvider, FilingRequest, FilingSubmissionResult, LiveMniTransport, MAX_MNI_RESPONSE_BYTES,
    MniTransportError, NS_XOP, PjeMniCourtFiler, SubmitOutcome, credentials, parse_entregar_manifestacao_http_reply,
    parse_entregar_manifestacao_reply, record_handoff_court_check, submit_filing, submit_filing_detached,
};
use app::services::vault;
use base64::Engine;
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
async fn protocol_is_preserved_on_every_partial_or_error_handoff_reply(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;

    for (status, body, proto, code, unconfirmed) in handoff_protocol_cases() {
        assert_handoff_keeps_protocol(&fx, a1.id, status, &body, proto, code, unconfirmed).await?;
    }
    Ok(())
}

fn handoff_protocol_cases() -> Vec<(u16, String, &'static str, &'static str, bool)> {
    let pdf = base64::engine::general_purpose::STANDARD.encode(minimal_pdf());
    let no_recibo = soap_reply(
        "<tip:sucesso>true</tip:sucesso><tip:protocoloRecebimento>PROT-NO-RECIBO-1</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261222143948</tip:dataOperacao>",
    );
    let bad_date = soap_reply(&format!(
        "<tip:sucesso>true</tip:sucesso><tip:protocoloRecebimento>PROT-BAD-DATE-1</tip:protocoloRecebimento>\
         <tip:dataOperacao>2026-BAD</tip:dataOperacao><tip:recibo>{pdf}</tip:recibo>"
    ));
    let rejected = soap_reply(
        "<tip:sucesso>false</tip:sucesso><tip:protocoloRecebimento>PROT-FALSE-OK-1</tip:protocoloRecebimento>",
    );
    let ok_500 = soap_reply(&format!(
        "<tip:sucesso>true</tip:sucesso><tip:protocoloRecebimento>PROT-HTTP-500-1</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261222143948</tip:dataOperacao><tip:recibo>{pdf}</tip:recibo>"
    ));
    vec![
        (200, no_recibo, "PROT-NO-RECIBO-1", "missing_court_receipt", false),
        (200, bad_date, "PROT-BAD-DATE-1", "invalid_court_timestamp", false),
        (200, rejected, "PROT-FALSE-OK-1", "mni_rejected_by_court", true),
        (500, ok_500, "PROT-HTTP-500-1", "mni_http_server_error", true),
        (
            200,
            truncated_reply("PROT-TRUNC-99"),
            "PROT-TRUNC-99",
            "unreadable_court_reply",
            true,
        ),
    ]
}

#[laravel::test]
async fn reads_mtom_multipart_reply_end_to_end(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;

    let receipt_pdf = b"%PDF-1.4\n% Recibo MTOM PJe\n%%EOF\n".to_vec();
    let boundary = "uuid:mtom-boundary-2026";
    let mtom_ct = format!(
        "multipart/related; type=\"application/xop+xml\"; boundary=\"{boundary}\"; \
         start=\"<root@pje.jus.br>\"; start-info=\"text/xml\""
    );
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote MTOM").await?;
    let _http = client::fake().with(
        MOCK_HTTPS_MNI,
        client::response()
            .status(200)
            .header("content-type", &mtom_ct)
            .body(build_mtom_body(boundary, "MNI-MTOM-2026-01", &receipt_pdf)),
    );
    let filer = build_mock_filer(fx.lawyer.id, a1.id);
    let SubmitOutcome::Filed {
        package: filed,
        receipt_vault_document_id,
        ..
    } = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?
    else {
        panic!("expected Filed for MTOM reply");
    };
    assert_eq!(filed.protocol_number_text().as_deref(), Some("MNI-MTOM-2026-01"));
    let stored = VaultDocument::find_or_fail(receipt_vault_document_id.expect("vault doc")).await?;
    assert_eq!(vault::contents(&stored).await?, receipt_pdf);
    Ok(())
}

#[laravel::test]
async fn reads_iso8859_1_and_numeric_entities_and_refuses_malformed_xml(_app: Application) -> laravel::Result<()> {
    let iso_bytes = build_iso8859_reply();
    let parsed = parse_entregar_manifestacao_http_reply(Some("text/xml; charset=ISO-8859-1"), &iso_bytes)
        .expect("ISO-8859-1 + numeric entities");
    assert_eq!(parsed.protocol_number, "MNI-ISO-8859");

    assert_unbalanced_and_depth_refused();
    assert_repeated_and_foreign_namespace_refused();
    Ok(())
}

fn build_iso8859_reply() -> Vec<u8> {
    let pdf_b64 = base64::engine::general_purpose::STANDARD.encode(minimal_pdf());
    let mut out = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>".to_vec();
    out.extend_from_slice(
        format!(
            "<soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Body>\
             <ser:entregarManifestacaoProcessualResposta xmlns:ser=\"{NS_SER}\" xmlns:tip=\"{NS_TIP}\">\
             <tip:sucesso>true</tip:sucesso><tip:mensagem>Manifesta"
        )
        .as_bytes(),
    );
    out.extend_from_slice(&[0xE7, 0xE3, 0x6F]); // "ção" in ISO-8859-1
    out.extend_from_slice(
        format!(
            " &#13; recebida</tip:mensagem>\
             <tip:protocoloRecebimento>&#x4D;NI-ISO-8859&#13;</tip:protocoloRecebimento>\
             <tip:dataOperacao>20261222143948</tip:dataOperacao>\
             <tip:recibo>{pdf_b64}</tip:recibo>\
             </ser:entregarManifestacaoProcessualResposta></soap:Body></soap:Envelope>"
        )
        .as_bytes(),
    );
    out
}

fn assert_unbalanced_and_depth_refused() {
    let pdf_b64 = base64::engine::general_purpose::STANDARD.encode(minimal_pdf());
    let unbalanced = format!(
        "<soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Body>\
         <ser:entregarManifestacaoProcessualResposta xmlns:ser=\"{NS_SER}\" xmlns:tip=\"{NS_TIP}\">\
         <tip:sucesso>true</tip:sucesso>"
    );
    assert_eq!(
        parse_entregar_manifestacao_reply(unbalanced.as_bytes()).unwrap_err(),
        MniTransportError::UnreadableReply
    );

    // Valid Body paired with deeply nested Header (> 64): without the depth limit this would parse as Ok.
    let deep_header_valid_body = format!(
        "<soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Header>{}{}</soap:Header><soap:Body>\
         <ser:entregarManifestacaoProcessualResposta xmlns:ser=\"{NS_SER}\" xmlns:tip=\"{NS_TIP}\">\
         <tip:sucesso>true</tip:sucesso><tip:protocoloRecebimento>PROT-DEEP-70</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261222143948</tip:dataOperacao><tip:recibo>{pdf_b64}</tip:recibo>\
         </ser:entregarManifestacaoProcessualResposta></soap:Body></soap:Envelope>",
        "<a>".repeat(70),
        "</a>".repeat(70),
    );
    assert_eq!(
        parse_entregar_manifestacao_reply(deep_header_valid_body.as_bytes()).unwrap_err(),
        MniTransportError::HandoffWithProtocol {
            code: "unreadable_court_reply",
            protocol_number: "PROT-DEEP-70".to_string(),
            protocol_unconfirmed: true,
            secondary_protocol: None,
            court_message: None,
            filed_at: None,
        }
    );
}

fn assert_repeated_and_foreign_namespace_refused() {
    let pdf_b64 = base64::engine::general_purpose::STANDARD.encode(minimal_pdf());
    assert_repeated_field_refused(&pdf_b64);
    assert_foreign_namespace_refused(&pdf_b64);
}

fn assert_repeated_field_refused(pdf_b64: &str) {
    let repeated = soap_reply(&format!(
        "<tip:sucesso>true</tip:sucesso><tip:sucesso>false</tip:sucesso>\
         <tip:protocoloRecebimento>PROT-DUP-FIELD-1</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261222143948</tip:dataOperacao><tip:recibo>{pdf_b64}</tip:recibo>"
    ));
    assert_eq!(
        parse_entregar_manifestacao_reply(repeated.as_bytes()).unwrap_err(),
        MniTransportError::HandoffWithProtocol {
            code: "unreadable_court_reply",
            protocol_number: "PROT-DUP-FIELD-1".to_string(),
            protocol_unconfirmed: true,
            secondary_protocol: None,
            court_message: None,
            filed_at: None,
        }
    );
}

fn assert_foreign_namespace_refused(pdf_b64: &str) {
    let foreign_wrap = format!(
        "<soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Body>\
         <evil:entregarManifestacaoProcessualResposta xmlns:evil=\"http://evil.example/mni\">\
         <evil:sucesso>true</evil:sucesso><evil:protocoloRecebimento>EVIL-999</evil:protocoloRecebimento>\
         <evil:dataOperacao>20261222143948</evil:dataOperacao><evil:recibo>{pdf_b64}</evil:recibo>\
         </evil:entregarManifestacaoProcessualResposta></soap:Body></soap:Envelope>"
    );
    assert_eq!(
        parse_entregar_manifestacao_reply(foreign_wrap.as_bytes()).unwrap_err(),
        MniTransportError::HandoffWithProtocol {
            code: "unreadable_court_reply",
            protocol_number: "EVIL-999".to_string(),
            protocol_unconfirmed: true,
            secondary_protocol: None,
            court_message: None,
            filed_at: None,
        }
    );

    let foreign_child = soap_reply(&format!(
        "<tip:sucesso>true</tip:sucesso><evil:inject xmlns:evil=\"http://evil.example/\">x</evil:inject>\
         <tip:protocoloRecebimento>PROT-REAL-NS-1</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261222143948</tip:dataOperacao><tip:recibo>{pdf_b64}</tip:recibo>"
    ));
    assert_eq!(
        parse_entregar_manifestacao_reply(foreign_child.as_bytes()).unwrap_err(),
        MniTransportError::HandoffWithProtocol {
            code: "unreadable_court_reply",
            protocol_number: "PROT-REAL-NS-1".to_string(),
            protocol_unconfirmed: true,
            secondary_protocol: None,
            court_message: None,
            filed_at: None,
        }
    );
}

struct PausableFiler {
    entered: Arc<Notify>,
    release: Arc<Notify>,
    calls: Arc<AtomicUsize>,
}

impl CourtFiler for PausableFiler {
    fn channel(&self) -> &'static str {
        "pje_mni"
    }

    fn submit<'a>(
        &'a self,
        _request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        let entered = self.entered.clone();
        let release = self.release.clone();
        let calls = self.calls.clone();
        Box::pin(async move {
            calls.fetch_add(1, Ordering::SeqCst);
            entered.notify_one();
            release.notified().await;
            Ok(FilingSubmissionResult {
                protocol_number: "PROT-TAB-CLOSED-01".to_string(),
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
async fn dropping_caller_future_mid_send_still_records_court_reply(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Pacote Aba Fechada").await?;
    let (entered, release, calls) = (
        Arc::new(Notify::new()),
        Arc::new(Notify::new()),
        Arc::new(AtomicUsize::new(0)),
    );
    let filer: Arc<dyn CourtFiler> = Arc::new(PausableFiler {
        entered: entered.clone(),
        release: release.clone(),
        calls: calls.clone(),
    });

    drop_caller_when_entered(&fx, &pkg, filer, &entered).await;
    release.notify_one();

    let final_pkg = wait_until_filed(pkg.id).await?;
    assert_eq!(final_pkg.status, "filed");
    assert_eq!(final_pkg.protocol_number_text().as_deref(), Some("PROT-TAB-CLOSED-01"));
    assert!(final_pkg.receipt_vault_document_id.is_some());
    assert_eq!(calls.load(Ordering::SeqCst), 1, "must execute strictly once");
    Ok(())
}

async fn drop_caller_when_entered(
    fx: &AutoFilingFixture,
    pkg: &FilingPackage,
    filer: Arc<dyn CourtFiler>,
    entered: &Notify,
) {
    let mut fut = Box::pin(submit_filing_detached(
        pkg.clone(),
        fx.legal_case.clone(),
        fx.lawyer.clone(),
        pkg.revision,
        None,
        filer,
    ));
    tokio::select! {
        _ = &mut fut => panic!("submit finished before court replied"),
        _ = entered.notified() => {}
    }
}

async fn wait_until_filed(package_id: i64) -> laravel::Result<FilingPackage> {
    let mut pkg = FilingPackage::find_or_fail(package_id).await?;
    for _ in 0..50 {
        if pkg.status == "filed" {
            return Ok(pkg);
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        pkg = FilingPackage::find_or_fail(package_id).await?;
    }
    Ok(pkg)
}

async fn assert_handoff_keeps_protocol(
    fx: &AutoFilingFixture,
    cred_id: i64,
    status: u16,
    body: &str,
    expected_proto: &str,
    expected_code: &str,
    expected_unconfirmed: bool,
) -> laravel::Result<()> {
    let case_fx = fixture_with_new_case(fx, false).await?;
    let pkg = prepare_confirmed_package(&case_fx, &case_fx.lawyer, expected_proto).await?;
    let _http = client::fake().with(MOCK_HTTPS_MNI, client::response().status(status).body(body.to_string()));
    let filer = build_mock_filer(case_fx.lawyer.id, cred_id);
    let out = submit_filing(&pkg, &case_fx.legal_case, &case_fx.lawyer, pkg.revision, None, &filer).await?;
    let SubmitOutcome::HandoffRequired {
        package, error_code, ..
    } = out
    else {
        panic!("expected HandoffRequired({expected_code}) for {expected_proto}");
    };
    assert_eq!(error_code, expected_code);
    assert_eq!(package.protocol_number_text().as_deref(), Some(expected_proto));
    assert_eq!(package.protocol_unconfirmed, expected_unconfirmed);
    assert!(package.handoff_requires_court_check);
    let absent = record_handoff_court_check(&package, &case_fx.lawyer, package.revision, true).await;
    assert!(
        absent.is_err(),
        "cannot declare absent without reason when protocol was saved"
    );
    Ok(())
}

fn truncated_reply(proto: &str) -> String {
    format!(
        "<soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Body>\
         <ser:entregarManifestacaoProcessualResposta xmlns:ser=\"{NS_SER}\" xmlns:tip=\"{NS_TIP}\">\
         <tip:sucesso>true</tip:sucesso>\
         <tip:protocoloRecebimento>{proto}</tip:protocoloRecebimento><tip:dataOperacao>2026"
    )
}

fn soap_reply(inner: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Body>\
         <ser:entregarManifestacaoProcessualResposta xmlns:ser=\"{NS_SER}\" xmlns:tip=\"{NS_TIP}\">\
         {inner}</ser:entregarManifestacaoProcessualResposta></soap:Body></soap:Envelope>"
    )
}

fn build_mtom_body(boundary: &str, protocol: &str, pdf_bytes: &[u8]) -> Vec<u8> {
    let xml = soap_reply(&format!(
        "<tip:sucesso>true</tip:sucesso><tip:mensagem>Protocolado via MTOM</tip:mensagem>\
         <tip:protocoloRecebimento>{protocol}</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261222143948</tip:dataOperacao>\
         <tip:recibo><xop:Include xmlns:xop=\"{NS_XOP}\" href=\"cid:recibo%40pje.jus.br\"/></tip:recibo>"
    ));
    let mut out = Vec::new();
    out.extend_from_slice(
        format!(
            "--{boundary}\r\n\
             Content-Type: application/xop+xml; charset=UTF-8; type=\"text/xml\"\r\n\
             Content-ID: <root@pje.jus.br>\r\n\r\n\
             {xml}\r\n\
             --{boundary}\r\n\
             Content-Type: application/pdf\r\n\
             Content-Transfer-Encoding: binary\r\n\
             Content-ID: <recibo@pje.jus.br>\r\n\r\n"
        )
        .as_bytes(),
    );
    out.extend_from_slice(pdf_bytes);
    out.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    out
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
