//! Review round tests for PR #458 — reply parsing, unconfirmed protocols, TCP salvage, MTOM, and XML comments (points 1, 3, 5, 6).

use std::sync::Arc;

use app::models::ActivityLog;
use app::services::court_filing::{
    CourtFilingRateLimiter, DisabledCloudA3Signer, FakeClock, FakeMniCertificateProvider, FakeMniTransport,
    LiveMniTransport, MAX_MNI_RESPONSE_BYTES, ManualCourtFiler, ManualReceiptInput, MniClientAuth, MniTransport,
    MniTransportError, NS_XOP, PjeMniCourtFiler, SubmitOutcome, cancel_package, credentials,
    parse_entregar_manifestacao_http_reply, parse_entregar_manifestacao_reply, parse_mni_datetime,
    record_handoff_court_check, record_handoff_court_check_with_reason, submit_filing,
};
use base64::Engine;
use laravel::http::client;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::{
    AutoFilingFixture, enroll_test_a1, fixture_with_new_case, minimal_pdf, prepare_confirmed_package, setup_fixture,
};

const MOCK_HTTPS_MNI: &str = "https://mock-pje.example.test/pje/intercomunicacao";
const NS_SOAP: &str = "http://schemas.xmlsoap.org/soap/envelope/";
const NS_SER: &str = "http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/";
const NS_TIP: &str = "http://www.cnj.jus.br/tipos-servico-intercomunicacao-2.2.2";

#[laravel::test]
async fn unconfirmed_protocol_placeholder_discard_cancel_and_override(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;

    assert_zero_placeholder_ignored(&fx, a1.id).await?;
    assert_unconfirmed_overridden_by_manual_receipt(&fx, a1.id).await?;
    assert_unconfirmed_discarded_with_reason(&fx, a1.id).await?;
    assert_unconfirmed_package_can_be_cancelled(&fx, a1.id).await?;
    Ok(())
}

async fn assert_zero_placeholder_ignored(fx: &AutoFilingFixture, cred_id: i64) -> laravel::Result<()> {
    let cfx = fixture_with_new_case(fx, false).await?;
    let pkg = prepare_confirmed_package(&cfx, &cfx.lawyer, "Zero Placeholder").await?;
    let body = soap_reply("<tip:sucesso>false</tip:sucesso><tip:protocoloRecebimento>0</tip:protocoloRecebimento>");
    let _http = client::fake().with(MOCK_HTTPS_MNI, client::response().status(200).body(body));
    let filer = build_mock_filer(cfx.lawyer.id, cred_id);
    let SubmitOutcome::HandoffRequired { package, .. } =
        submit_filing(&pkg, &cfx.legal_case, &cfx.lawyer, pkg.revision, None, &filer).await?
    else {
        panic!("expected HandoffRequired");
    };
    assert_eq!(package.protocol_number_text(), None);
    assert!(!package.protocol_unconfirmed);
    let cleared = record_handoff_court_check(&package, &cfx.lawyer, package.revision, true).await?;
    assert!(!cleared.handoff_requires_court_check);
    Ok(())
}

async fn assert_unconfirmed_overridden_by_manual_receipt(fx: &AutoFilingFixture, cred_id: i64) -> laravel::Result<()> {
    let (cfx, package) = submit_unconfirmed_handoff(fx, cred_id, "PROT-UNCONF-1").await?;
    assert!(package.protocol_unconfirmed);
    let receipt = ManualReceiptInput {
        protocol_number: "PROT-REAL-2026".to_string(),
        filed_at: laravel::now().timestamp(),
        receipt_bytes: minimal_pdf(),
    };
    let SubmitOutcome::Filed { package: filed, .. } = submit_filing(
        &package,
        &cfx.legal_case,
        &cfx.lawyer,
        package.revision,
        Some(receipt),
        &ManualCourtFiler,
    )
    .await?
    else {
        panic!("manual receipt with different real protocol must override unconfirmed candidate");
    };
    assert_eq!(filed.protocol_number_text().as_deref(), Some("PROT-REAL-2026"));
    assert!(!filed.protocol_unconfirmed);
    Ok(())
}

async fn assert_unconfirmed_discarded_with_reason(fx: &AutoFilingFixture, cred_id: i64) -> laravel::Result<()> {
    let (cfx, package) = submit_unconfirmed_handoff(fx, cred_id, "PROT-UNCONF-2").await?;
    assert!(
        record_handoff_court_check(&package, &cfx.lawyer, package.revision, true)
            .await
            .is_err(),
        "must require written reason to discard unconfirmed number"
    );
    let cleared = record_handoff_court_check_with_reason(
        &package,
        &cfx.lawyer,
        package.revision,
        true,
        Some("Conferido no PJe: não há protocolo nos autos."),
    )
    .await?;
    assert!(!cleared.handoff_requires_court_check);
    assert_eq!(cleared.protocol_number_text(), None);
    assert!(!cleared.protocol_unconfirmed);
    assert_discard_audit_logged(cfx.firm.id, cleared.id).await
}

async fn assert_unconfirmed_package_can_be_cancelled(fx: &AutoFilingFixture, cred_id: i64) -> laravel::Result<()> {
    let (cfx, package) = submit_unconfirmed_handoff(fx, cred_id, "PROT-UNCONF-3").await?;
    let cancelled = cancel_package(&package, &cfx.lawyer, package.revision).await?;
    assert_eq!(cancelled.status, "cancelled");
    Ok(())
}

async fn submit_unconfirmed_handoff(
    fx: &AutoFilingFixture,
    cred_id: i64,
    proto: &str,
) -> laravel::Result<(AutoFilingFixture, app::models::FilingPackage)> {
    let cfx = fixture_with_new_case(fx, false).await?;
    let pkg = prepare_confirmed_package(&cfx, &cfx.lawyer, proto).await?;
    let body = soap_reply(&format!(
        "<tip:sucesso>false</tip:sucesso><tip:protocoloRecebimento>{proto}</tip:protocoloRecebimento>"
    ));
    let _http = client::fake().with(MOCK_HTTPS_MNI, client::response().status(200).body(body));
    let filer = build_mock_filer(cfx.lawyer.id, cred_id);
    let SubmitOutcome::HandoffRequired { package, .. } =
        submit_filing(&pkg, &cfx.legal_case, &cfx.lawyer, pkg.revision, None, &filer).await?
    else {
        panic!("expected HandoffRequired");
    };
    Ok((cfx, package))
}

async fn assert_discard_audit_logged(firm_id: i64, package_id: i64) -> laravel::Result<()> {
    let log = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(firm_id)
                & ActivityLog::subject_id.eq(Some(package_id))
                & ActivityLog::action.eq("filing_package.court_check_recorded"),
        )
        .order_by(ActivityLog::id.desc())
        .first()
        .await?
        .expect("court_check_recorded activity");
    assert_eq!(log.metadata["has_discard_reason"], serde_json::json!(true));
    assert!(
        log.metadata.get("reason").is_none(),
        "reason must never be plaintext in activity_log"
    );
    assert!(log.metadata["discarded_unconfirmed_protocol_sha256"].is_string());
    let reloaded = app::models::FilingPackage::find_or_fail(package_id).await?;
    assert_eq!(
        reloaded.court_check_reason_text().as_deref(),
        Some("Conferido no PJe: não há protocolo nos autos.")
    );
    Ok(())
}

#[laravel::test]
async fn salvages_protocol_from_cut_tcp_connection_and_oversized_reply(_app: Application) -> laravel::Result<()> {
    let cut_err = run_local_tcp_scenario(
        "HTTP/1.1 200 OK\r\nContent-Type: text/xml; charset=UTF-8\r\nContent-Length: 50000\r\n\r\n\
         <soap:Envelope><soap:Body><tip:protocoloRecebimento>PROT-TCP-CUT-42</tip:protocoloRecebimento>",
        MAX_MNI_RESPONSE_BYTES,
    )
    .await;
    assert_eq!(
        cut_err,
        MniTransportError::HandoffWithProtocol {
            code: "connection_lost_after_submit",
            protocol_number: "PROT-TCP-CUT-42".to_string(),
            protocol_unconfirmed: true,
            secondary_protocol: None,
            court_message: None,
            filed_at: None,
        }
    );

    let big_body = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: 2048\r\n\r\n\
         <tip:protocoloRecebimento>PROT-BIG-99</tip:protocoloRecebimento>{}",
        "X".repeat(2000)
    );
    let cap_err = run_local_tcp_scenario(&big_body, 128).await;
    assert_eq!(
        cap_err,
        MniTransportError::HandoffWithProtocol {
            code: "court_reply_too_large",
            protocol_number: "PROT-BIG-99".to_string(),
            protocol_unconfirmed: true,
            secondary_protocol: None,
            court_message: None,
            filed_at: None,
        }
    );
    Ok(())
}

async fn run_local_tcp_scenario(raw_http_response: &str, max_bytes: usize) -> MniTransportError {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind loopback");
    let addr = listener.local_addr().expect("addr");
    let payload = raw_http_response.as_bytes().to_vec();
    let server = tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf).await;
            let _ = stream.write_all(&payload).await;
            let _ = stream.flush().await;
            drop(stream);
        }
    });
    let endpoint = format!("http://127.0.0.1:{}/mni", addr.port());
    let transport =
        LiveMniTransport::for_loopback_http_test(&endpoint, Arc::new(FakeMniCertificateProvider::default()), max_bytes);
    let auth = MniClientAuth::A1Pfx {
        pfx: credentials::SecretBytes::new(b"pfx".to_vec()),
        pin: credentials::SecretBytes::from_string("pin".to_string()),
    };
    let soap = credentials::SecretBytes::from_string("<soap/>".to_string());
    let err = transport
        .send_manifestacao(&endpoint, &soap, auth)
        .await
        .expect_err("must salvage as handoff");
    let _ = server.await;
    err
}

#[laravel::test]
async fn lenient_encodings_cdata_dual_protocols_mtom_and_xml_comments(_app: Application) -> laravel::Result<()> {
    assert_latin1_mislabelled_and_utf16();
    assert_cdata_html_and_dual_protocols();
    assert_mtom_quoted_printable_and_midline_boundary();
    assert_xml_comment_and_nested_sucesso_refused();
    Ok(())
}

fn assert_latin1_mislabelled_and_utf16() {
    let mut bad_utf8 = b"<tip:sucesso>true</tip:sucesso><tip:mensagem>A\xE7\xE3o</tip:mensagem>\
        <tip:protocoloRecebimento>PROT-LATIN1-77</tip:protocoloRecebimento>"
        .to_vec();
    bad_utf8.extend_from_slice(b"<truncated");
    assert_eq!(
        parse_entregar_manifestacao_http_reply(Some("text/xml; charset=UTF-8"), &bad_utf8).unwrap_err(),
        MniTransportError::HandoffWithProtocol {
            code: "unreadable_court_reply",
            protocol_number: "PROT-LATIN1-77".to_string(),
            protocol_unconfirmed: true,
            secondary_protocol: None,
            court_message: None,
            filed_at: None,
        }
    );

    let pdf_b64 = base64::engine::general_purpose::STANDARD.encode(minimal_pdf());
    let xml = soap_reply(&format!(
        "<tip:sucesso>true</tip:sucesso><tip:protocoloRecebimento>PROT-UTF16-88</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261222143948</tip:dataOperacao><tip:recibo>{pdf_b64}</tip:recibo>"
    ));
    let mut utf16 = vec![0xFF, 0xFE];
    for u in xml.encode_utf16() {
        utf16.extend_from_slice(&u.to_le_bytes());
    }
    let parsed = parse_entregar_manifestacao_http_reply(Some("text/xml; charset=UTF-16LE"), &utf16).unwrap();
    assert_eq!(parsed.protocol_number, "PROT-UTF16-88");
}

fn assert_cdata_html_and_dual_protocols() {
    let pdf_b64 = base64::engine::general_purpose::STANDARD.encode(minimal_pdf());
    let cdata_ok = soap_reply(&format!(
        "<tip:sucesso>true</tip:sucesso><tip:mensagem><![CDATA[<html><body>Protocolado</body></html>]]></tip:mensagem>\
         <tip:protocoloRecebimento>PROT-CDATA-1</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261222143948</tip:dataOperacao><tip:recibo>{pdf_b64}</tip:recibo>"
    ));
    assert_eq!(
        parse_entregar_manifestacao_reply(cdata_ok.as_bytes())
            .expect("CDATA html in clean SOAP must not trigger CAPTCHA")
            .protocol_number,
        "PROT-CDATA-1"
    );

    let dual = soap_reply(
        "<tip:sucesso>true</tip:sucesso>\
         <tip:protocoloRecebimento>PROT-FIRST-11</tip:protocoloRecebimento>\
         <tip:protocoloRecebimento>PROT-SECOND-22</tip:protocoloRecebimento>",
    );
    assert_eq!(
        parse_entregar_manifestacao_reply(dual.as_bytes()).unwrap_err(),
        MniTransportError::HandoffWithProtocol {
            code: "unreadable_court_reply",
            protocol_number: "PROT-FIRST-11".to_string(),
            protocol_unconfirmed: true,
            secondary_protocol: Some("PROT-SECOND-22".to_string()),
            court_message: None,
            filed_at: None,
        }
    );
}

fn assert_mtom_quoted_printable_and_midline_boundary() {
    let boundary = "bound-2026";
    let ct = format!("multipart/related; boundary=\"{boundary}\"; start=\"<root>\"");
    let xml = soap_reply(&format!(
        "<tip:sucesso>true</tip:sucesso><tip:protocoloRecebimento>PROT-MTOM-55</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261222143948</tip:dataOperacao>\
         <tip:recibo><xop:Include xmlns:xop=\"{NS_XOP}\" href=\"cid:rec\"/></tip:recibo>"
    ));

    let qp_body = format!(
        "--{boundary}\r\nContent-Type: application/xop+xml\r\nContent-ID: <root>\r\n\r\n{xml}\r\n\
         --{boundary}\r\nContent-Type: application/pdf\r\nContent-Transfer-Encoding: quoted-printable\r\n\
         Content-ID: <rec>\r\n\r\n%PDF-1.4=0A%%EOF\r\n--{boundary}--\r\n"
    );
    assert_eq!(
        parse_entregar_manifestacao_http_reply(Some(&ct), qp_body.as_bytes()).unwrap_err(),
        MniTransportError::HandoffWithProtocol {
            code: "missing_court_receipt",
            protocol_number: "PROT-MTOM-55".to_string(),
            protocol_unconfirmed: false,
            secondary_protocol: None,
            court_message: None,
            filed_at: Some(parse_mni_datetime("20261222143948").expect("date")),
        }
    );

    let pdf_with_midline = format!("%PDF-1.4\n% inline --{boundary} marker\n%%EOF\n").into_bytes();
    let mut good_body = format!(
        "--{boundary}\r\nContent-Type: application/xop+xml\r\nContent-ID: <root>\r\n\r\n{xml}\r\n\
         --{boundary}\r\nContent-Type: application/pdf\r\nContent-Transfer-Encoding: binary\r\n\
         Content-ID: <rec>\r\n\r\n"
    )
    .into_bytes();
    good_body.extend_from_slice(&pdf_with_midline);
    good_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let ok = parse_entregar_manifestacao_http_reply(Some(&ct), &good_body).expect("mid-line boundary ignored");
    assert_eq!(ok.receipt_pdf, pdf_with_midline);
}

fn assert_xml_comment_and_nested_sucesso_refused() {
    let pdf_b64 = base64::engine::general_purpose::STANDARD.encode(minimal_pdf());
    let comment_spoof = soap_reply(&format!(
        "<tip:sucesso><!--true--></tip:sucesso>\
         <tip:protocoloRecebimento>PROT-COMMENT-1</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261222143948</tip:dataOperacao><tip:recibo>{pdf_b64}</tip:recibo>"
    ));
    assert!(parse_entregar_manifestacao_reply(comment_spoof.as_bytes()).is_err());

    let nested_spoof = soap_reply(&format!(
        "<tip:sucesso><inner>true</inner></tip:sucesso>\
         <tip:protocoloRecebimento>PROT-NESTED-1</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261222143948</tip:dataOperacao><tip:recibo>{pdf_b64}</tip:recibo>"
    ));
    assert!(parse_entregar_manifestacao_reply(nested_spoof.as_bytes()).is_err());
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

#[laravel::test]
async fn pre_send_connect_refused_is_retryable_failure_and_court_message_respects_seal(
    _app: Application,
) -> laravel::Result<()> {
    assert_connect_refused_is_pre_send_retryable().await;
    assert_court_message_shown_on_public_and_stripped_on_sealed().await?;
    Ok(())
}

async fn assert_connect_refused_is_pre_send_retryable() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let closed_port = listener.local_addr().expect("addr").port();
    drop(listener);
    let endpoint = format!("http://127.0.0.1:{closed_port}/mni");
    let transport = LiveMniTransport::for_loopback_http_test(
        &endpoint,
        Arc::new(FakeMniCertificateProvider::default()),
        MAX_MNI_RESPONSE_BYTES,
    );
    let auth = MniClientAuth::A1Pfx {
        pfx: credentials::SecretBytes::new(b"pfx".to_vec()),
        pin: credentials::SecretBytes::from_string("pin".to_string()),
    };
    let soap = credentials::SecretBytes::from_string("<soap/>".to_string());
    let err = transport
        .send_manifestacao(&endpoint, &soap, auth)
        .await
        .expect_err("closed port must fail");
    assert_eq!(
        err,
        MniTransportError::PreSend {
            code: "court_connection_failed",
            retryable: true,
        }
    );
}

async fn assert_court_message_shown_on_public_and_stripped_on_sealed() -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let rejection = soap_reply(
        "<tip:sucesso>false</tip:sucesso>\
         <tip:mensagem>Processo baixado em definitivo &lt;script&gt;</tip:mensagem>\
         <tip:protocoloRecebimento>0</tip:protocoloRecebimento>",
    );
    let parsed_err = parse_entregar_manifestacao_reply(rejection.as_bytes()).unwrap_err();
    let pub_pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Público com mensagem").await?;
    let pub_filer = build_fake_failing_filer(fx.lawyer.id, a1.id, parsed_err.clone());
    let pub_out = submit_filing(&pub_pkg, &fx.legal_case, &fx.lawyer, pub_pkg.revision, None, &pub_filer).await?;
    let SubmitOutcome::HandoffRequired { court_message, .. } = pub_out else {
        panic!("expected HandoffRequired");
    };
    assert_eq!(
        court_message.as_deref(),
        Some("Processo baixado em definitivo <script>")
    );

    let sealed_fx = fixture_with_new_case(&fx, true).await?;
    let sealed_pkg = prepare_confirmed_package(&sealed_fx, &fx.lawyer, "Sigiloso sem mensagem").await?;
    let sealed_filer = build_fake_failing_filer(fx.lawyer.id, a1.id, parsed_err);
    let sealed_out = submit_filing(
        &sealed_pkg,
        &sealed_fx.legal_case,
        &fx.lawyer,
        sealed_pkg.revision,
        None,
        &sealed_filer,
    )
    .await?;
    let SubmitOutcome::HandoffRequired { court_message, .. } = sealed_out else {
        panic!("expected HandoffRequired on sealed case");
    };
    assert_eq!(court_message, None, "sealed case must never expose court <mensagem>");
    Ok(())
}

fn build_fake_failing_filer(user_id: i64, cred_id: i64, err: MniTransportError) -> PjeMniCourtFiler {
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
