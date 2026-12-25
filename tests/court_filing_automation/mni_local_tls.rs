//! Real local TLS/mTLS server tests for `LiveMniTransport` (#457).
//!
//! Exercises actual TLS 1.2/1.3 handshakes on `127.0.0.1` with ephemeral CA/server/client certs
//! (zero external network traffic, zero real court endpoints):
//! - mTLS client certificate asked for and presented (with `IcpBrasilA1CertificateProvider`)
//! - Untrusted server certificate refused at TLS handshake (`PreSend { retryable: true }`)
//! - HTTP 302 redirect not followed (`CaptchaOrBlock`, server hit count == 1)
//! - Connect refused (`PreSend { retryable: true }`)
//! - Read timeout over TLS (`TimeoutAfterSubmit`, `handoff_required`)
//! - Cut body over TLS (`HandoffWithProtocol`, salvaged as unconfirmed)
//! - HTTP 401 (`mni_auth_rejected`) and HTTP 500 without SOAP (`mni_http_server_error`)
//! - `Content-Encoding: gzip` SOAP response decoded and parsed safely

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use app::services::court_filing::credentials::SecretBytes;
use app::services::court_filing::{
    IcpBrasilA1CertificateProvider, LiveMniTransport, LoopbackTlsTestConfig, MAX_MNI_RESPONSE_BYTES, MniClientAuth,
    MniTransport, MniTransportError,
};
use base64::Engine;
use flate2::Compression;
use flate2::write::GzEncoder;
use laravel::testing::prelude::*;
use rustls::RootCertStore;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::WebPkiClientVerifier;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

use super::minimal_pdf;
use crate::common::certs::{GeneratedPfx, TaxIdExt, TestCertSpec, generate_localhost_server_cert, generate_pfx};

const NS_SOAP: &str = "http://schemas.xmlsoap.org/soap/envelope/";
const NS_SER: &str = "http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/";
const NS_TIP: &str = "http://www.cnj.jus.br/tipos-servico-intercomunicacao-2.2.2";
const TEST_PIN: &str = "TlsMniPin#2026";

pub(super) enum TlsServerAction {
    RawBytes(Vec<u8>),
    SleepThenClose(Duration),
}

pub(super) struct SpawnedTlsServer {
    pub endpoint: String,
    pub hits: Arc<AtomicUsize>,
    pub client_cert_seen: Arc<AtomicUsize>,
    pub handle: tokio::task::JoinHandle<()>,
}

fn generate_ecpf_fixture() -> GeneratedPfx {
    generate_pfx(TestCertSpec {
        common_name: "DRA ANA TESTE MNI:12345678909",
        tax_id_ext: Some(TaxIdExt::Cpf("12345678909")),
        not_before: (2026, 1, 1),
        not_after: (2028, 12, 31),
        is_ca: false,
        digital_signature: true,
        legacy_pbes1: false,
        password: TEST_PIN,
    })
}

fn build_tls_acceptor(pfx: &GeneratedPfx, require_client_cert: bool) -> TlsAcceptor {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let (server_cert_der, server_key_der) = generate_localhost_server_cert(&pfx.ca_key_pem);
    let cert_chain = vec![CertificateDer::from(server_cert_der)];
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(server_key_der));
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let builder = rustls::ServerConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .expect("protocol versions");
    let config = if require_client_cert {
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from(pfx.ca_der.clone())).expect("add root");
        let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider)
            .build()
            .expect("verifier");
        builder
            .with_client_cert_verifier(verifier)
            .with_single_cert(cert_chain, key)
            .expect("mtls server config")
    } else {
        builder
            .with_no_client_auth()
            .with_single_cert(cert_chain, key)
            .expect("tls server config")
    };
    TlsAcceptor::from(Arc::new(config))
}

pub(super) async fn spawn_tls_server(
    pfx: &GeneratedPfx,
    require_client_cert: bool,
    action: TlsServerAction,
) -> SpawnedTlsServer {
    let acceptor = build_tls_acceptor(pfx, require_client_cert);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let hits = Arc::new(AtomicUsize::new(0));
    let client_cert_seen = Arc::new(AtomicUsize::new(0));
    let handle = tokio::spawn(serve_single_tls_conn(
        listener,
        acceptor,
        hits.clone(),
        client_cert_seen.clone(),
        action,
    ));
    SpawnedTlsServer {
        endpoint: format!("https://127.0.0.1:{port}/pje/intercomunicacao"),
        hits,
        client_cert_seen,
        handle,
    }
}

pub(super) async fn serve_single_tls_conn(
    listener: TcpListener,
    acceptor: TlsAcceptor,
    hits: Arc<AtomicUsize>,
    client_cert_seen: Arc<AtomicUsize>,
    action: TlsServerAction,
) {
    let Ok((stream, _)) = listener.accept().await else {
        return;
    };
    let Ok(mut tls) = acceptor.accept(stream).await else {
        return;
    };
    hits.fetch_add(1, Ordering::SeqCst);
    let has_cert = tls
        .get_ref()
        .1
        .peer_certificates()
        .is_some_and(|certs| !certs.is_empty());
    if has_cert {
        client_cert_seen.fetch_add(1, Ordering::SeqCst);
    }
    let mut buf = [0u8; 4096];
    let _ = tls.read(&mut buf).await;
    match action {
        TlsServerAction::RawBytes(bytes) => {
            let _ = tls.write_all(&bytes).await;
            let _ = tls.flush().await;
        }
        TlsServerAction::SleepThenClose(delay) => {
            tokio::time::sleep(delay).await;
        }
    }
    drop(tls);
}

fn transport_for(endpoint: &str, ca_pem: Option<&str>, request_timeout_ms: i64) -> LiveMniTransport {
    LiveMniTransport::for_loopback_tls_test(
        LoopbackTlsTestConfig {
            allowed_endpoint: endpoint.to_string(),
            ca_cert_pem: ca_pem.map(|p| p.as_bytes().to_vec()),
            max_response_bytes: MAX_MNI_RESPONSE_BYTES,
            connect_timeout_ms: 3_000,
            request_timeout_ms,
        },
        Arc::new(IcpBrasilA1CertificateProvider),
    )
}

fn client_auth(pfx: &GeneratedPfx) -> MniClientAuth {
    MniClientAuth::A1Pfx {
        pfx: SecretBytes::new(pfx.pfx_bytes.clone()),
        pin: SecretBytes::from_string(TEST_PIN.to_string()),
    }
}

pub(super) fn valid_soap_body(protocol: &str) -> String {
    let pdf_b64 = base64::engine::general_purpose::STANDARD.encode(minimal_pdf());
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Body>\
         <ser:entregarManifestacaoProcessualResposta xmlns:ser=\"{NS_SER}\" xmlns:tip=\"{NS_TIP}\">\
         <tip:sucesso>true</tip:sucesso><tip:mensagem>Protocolado</tip:mensagem>\
         <tip:protocoloRecebimento>{protocol}</tip:protocoloRecebimento>\
         <tip:dataOperacao>20261223120000</tip:dataOperacao><tip:recibo>{pdf_b64}</tip:recibo>\
         </ser:entregarManifestacaoProcessualResposta></soap:Body></soap:Envelope>"
    )
}

#[laravel::test]
async fn live_mni_transport_mtls_handshake_gzip_and_untrusted_ca(_app: Application) -> laravel::Result<()> {
    let pfx = generate_ecpf_fixture();
    let soap_req = SecretBytes::from_string("<soap/>".to_string());

    assert_mtls_success_and_client_cert_presented(&pfx, &soap_req).await;
    assert_gzip_response_decoded_over_mtls(&pfx, &soap_req).await;
    assert_cut_and_damaged_gzip_keep_the_protocol(&pfx, &soap_req).await;
    assert_untrusted_server_ca_fails_pre_send(&pfx, &soap_req).await;
    Ok(())
}

async fn assert_mtls_success_and_client_cert_presented(pfx: &GeneratedPfx, soap_req: &SecretBytes) {
    let body = valid_soap_body("PROT-MTLS-2026-01");
    let raw = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/xml; charset=UTF-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let srv = spawn_tls_server(pfx, true, TlsServerAction::RawBytes(raw.into_bytes())).await;
    let transport = transport_for(&srv.endpoint, Some(&pfx.ca_pem), 5_000);
    let resp = transport
        .send_manifestacao(&srv.endpoint, soap_req, client_auth(pfx))
        .await
        .expect("mTLS request must succeed");
    let _ = srv.handle.await;
    assert_eq!(srv.client_cert_seen.load(Ordering::SeqCst), 1);
    assert_eq!(resp.protocol_number, "PROT-MTLS-2026-01");
    assert!(resp.receipt_pdf.starts_with(b"%PDF-"));
}

async fn assert_gzip_response_decoded_over_mtls(pfx: &GeneratedPfx, soap_req: &SecretBytes) {
    let body = valid_soap_body("PROT-GZIP-2026-02");
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(body.as_bytes()).expect("gzip write");
    let compressed = gz.finish().expect("gzip finish");
    let mut raw = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/xml; charset=UTF-8\r\nContent-Encoding: gzip\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        compressed.len()
    )
    .into_bytes();
    raw.extend_from_slice(&compressed);

    let srv = spawn_tls_server(pfx, true, TlsServerAction::RawBytes(raw)).await;
    let transport = transport_for(&srv.endpoint, Some(&pfx.ca_pem), 5_000);
    let resp = transport
        .send_manifestacao(&srv.endpoint, soap_req, client_auth(pfx))
        .await
        .expect("gzip MNI reply must decode cleanly");
    let _ = srv.handle.await;
    assert_eq!(resp.protocol_number, "PROT-GZIP-2026-02");
}

/// Two ways to lose the end of a compressed reply: the connection drops (fewer bytes than announced)
/// or the court itself sends an incomplete stream. The number at the start must survive both.
async fn assert_cut_and_damaged_gzip_keep_the_protocol(pfx: &GeneratedPfx, soap_req: &SecretBytes) {
    let mut gz = GzEncoder::new(Vec::new(), Compression::none());
    gz.write_all(valid_soap_body("PROT-GZIP-CUT-03").as_bytes())
        .expect("gzip write");
    let mut cut = gz.finish().expect("gzip finish");
    cut.truncate(cut.len() - 60);
    for (missing, code) in [(60, "connection_lost_after_submit"), (0, "unreadable_court_reply")] {
        let mut raw = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/xml; charset=UTF-8\r\nContent-Encoding: gzip\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n",
            cut.len() + missing
        )
        .into_bytes();
        raw.extend_from_slice(&cut);
        let srv = spawn_tls_server(pfx, true, TlsServerAction::RawBytes(raw)).await;
        let err = transport_for(&srv.endpoint, Some(&pfx.ca_pem), 5_000)
            .send_manifestacao(&srv.endpoint, soap_req, client_auth(pfx))
            .await
            .expect_err("an incomplete reply is never a success");
        let _ = srv.handle.await;
        assert_eq!(
            err,
            MniTransportError::HandoffWithProtocol {
                code,
                protocol_number: "PROT-GZIP-CUT-03".to_string(),
                protocol_unconfirmed: true,
                secondary_protocol: None,
                court_message: None,
                filed_at: None,
            }
        );
    }
}

async fn assert_untrusted_server_ca_fails_pre_send(pfx: &GeneratedPfx, soap_req: &SecretBytes) {
    let srv = spawn_tls_server(pfx, false, TlsServerAction::RawBytes(Vec::new())).await;
    let transport = transport_for(&srv.endpoint, None, 5_000);
    let err = transport
        .send_manifestacao(&srv.endpoint, soap_req, client_auth(pfx))
        .await
        .expect_err("untrusted CA must fail TLS handshake");
    let _ = srv.handle.await;
    assert_eq!(srv.hits.load(Ordering::SeqCst), 0);
    assert_eq!(
        err,
        MniTransportError::PreSend {
            code: "court_tls_handshake_failed",
            retryable: true,
        }
    );
}

#[laravel::test]
async fn live_mni_transport_tls_redirect_timeout_cut_body_and_http_errors(_app: Application) -> laravel::Result<()> {
    let pfx = generate_ecpf_fixture();
    let soap_req = SecretBytes::from_string("<soap/>".to_string());

    assert_redirect_not_followed_over_tls(&pfx, &soap_req).await;
    assert_connect_refused_over_tls_is_pre_send(&pfx, &soap_req).await;
    assert_read_timeout_over_tls_is_handoff(&pfx, &soap_req).await;
    assert_cut_body_over_tls_salvages_protocol(&pfx, &soap_req).await;
    assert_http_401_and_500_over_tls(&pfx, &soap_req).await;
    Ok(())
}

async fn assert_redirect_not_followed_over_tls(pfx: &GeneratedPfx, soap_req: &SecretBytes) {
    let raw =
        b"HTTP/1.1 302 Found\r\nLocation: https://127.0.0.1:9/other\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_vec();
    let srv = spawn_tls_server(pfx, true, TlsServerAction::RawBytes(raw)).await;
    let transport = transport_for(&srv.endpoint, Some(&pfx.ca_pem), 5_000);
    let err = transport
        .send_manifestacao(&srv.endpoint, soap_req, client_auth(pfx))
        .await
        .expect_err("302 must not be followed");
    let _ = srv.handle.await;
    assert_eq!(srv.hits.load(Ordering::SeqCst), 1);
    assert_eq!(err, MniTransportError::CaptchaOrBlock);
}

async fn assert_connect_refused_over_tls_is_pre_send(pfx: &GeneratedPfx, soap_req: &SecretBytes) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    drop(listener);
    let endpoint = format!("https://127.0.0.1:{port}/pje/intercomunicacao");
    let transport = transport_for(&endpoint, Some(&pfx.ca_pem), 5_000);
    let err = transport
        .send_manifestacao(&endpoint, soap_req, client_auth(pfx))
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

async fn assert_read_timeout_over_tls_is_handoff(pfx: &GeneratedPfx, soap_req: &SecretBytes) {
    let srv = spawn_tls_server(pfx, true, TlsServerAction::SleepThenClose(Duration::from_millis(600))).await;
    let transport = transport_for(&srv.endpoint, Some(&pfx.ca_pem), 200);
    let err = transport
        .send_manifestacao(&srv.endpoint, soap_req, client_auth(pfx))
        .await
        .expect_err("read timeout must trigger handoff");
    let _ = srv.handle.await;
    assert_eq!(srv.hits.load(Ordering::SeqCst), 1);
    assert_eq!(err, MniTransportError::TimeoutAfterSubmit);
}

async fn assert_cut_body_over_tls_salvages_protocol(pfx: &GeneratedPfx, soap_req: &SecretBytes) {
    let raw = b"HTTP/1.1 200 OK\r\nContent-Type: text/xml; charset=UTF-8\r\nContent-Length: 50000\r\n\r\n\
        <soap:Envelope><soap:Body><tip:protocoloRecebimento>PROT-TLS-CUT-7</tip:protocoloRecebimento>"
        .to_vec();
    let srv = spawn_tls_server(pfx, true, TlsServerAction::RawBytes(raw)).await;
    let transport = transport_for(&srv.endpoint, Some(&pfx.ca_pem), 5_000);
    let err = transport
        .send_manifestacao(&srv.endpoint, soap_req, client_auth(pfx))
        .await
        .expect_err("cut TLS body must salvage");
    let _ = srv.handle.await;
    assert_eq!(
        err,
        MniTransportError::HandoffWithProtocol {
            code: "connection_lost_after_submit",
            protocol_number: "PROT-TLS-CUT-7".to_string(),
            protocol_unconfirmed: true,
            secondary_protocol: None,
            court_message: None,
            filed_at: None,
        }
    );
}

async fn assert_http_401_and_500_over_tls(pfx: &GeneratedPfx, soap_req: &SecretBytes) {
    let raw_401 = b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec();
    let srv_401 = spawn_tls_server(pfx, true, TlsServerAction::RawBytes(raw_401)).await;
    let err_401 = transport_for(&srv_401.endpoint, Some(&pfx.ca_pem), 5_000)
        .send_manifestacao(&srv_401.endpoint, soap_req, client_auth(pfx))
        .await
        .expect_err("401 must fail");
    let _ = srv_401.handle.await;
    assert_eq!(err_401, MniTransportError::Fault("mni_auth_rejected"));

    let raw_500 = b"HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\n\
        Content-Length: 14\r\nConnection: close\r\n\r\nInternal error"
        .to_vec();
    let srv_500 = spawn_tls_server(pfx, true, TlsServerAction::RawBytes(raw_500)).await;
    let err_500 = transport_for(&srv_500.endpoint, Some(&pfx.ca_pem), 5_000)
        .send_manifestacao(&srv_500.endpoint, soap_req, client_auth(pfx))
        .await
        .expect_err("500 must fail");
    let _ = srv_500.handle.await;
    assert_eq!(err_500, MniTransportError::Fault("mni_http_server_error"));
}
