//! Loopback mTLS wire tests for `SefinNacionalProvider` (zero external network calls) (#439).

use std::sync::Arc;

use app::services::certificates::{LoadedA1Certificate, SecretBytes};
use app::services::nfse::provider::{
    CancelNfseOutcome, CancelNfseRequest, EmitDpsOutcome, EmitDpsRequest, NfseEmissionPayload, NfseEnvironment,
    NfseProvider, NfseTransportError, QueryCancellationOutcome, QueryCancellationRequest, QueryDpsOutcome,
    QueryDpsRequest,
};
use app::services::nfse::routing::IBGE_SAO_PAULO;
use app::services::nfse::sefin::SefinNacionalProvider;
use app::services::nfse::tax_rates::rates_on;
use app::services::nfse::xml::{IbsCbsClassification, TakerData, gzip_base64_decode, gzip_base64_encode};
use app::services::nfse::{ApproximateTaxes, NationalFields, SplitRules, split_fee};
use laravel::time::Timestamp;
use rustls::RootCertStore;
use rustls::server::WebPkiClientVerifier;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

use crate::common::certs::{generate_ecnpj_pfx, generate_localhost_server_cert};

use super::routing_and_xsd::assert_valid_xsd;

const TEST_CNPJ: &str = "11222333000181";
const ACCESS_KEY: &str = "355030822112223330001810000000001001261200000A7K00";

fn fixed_now() -> Timestamp {
    Timestamp::from_second(1_797_950_000).expect("valid timestamp")
}

/// The fee of R$ 1.000,00 split at 5% of ISS, without a reduction.
fn national_fields() -> NationalFields {
    let rules = SplitRules {
        rates: rates_on("2027-01-01").expect("rates of 2027"),
        iss_rate_bps: Some(500),
        reduction_bps: 0,
        public_level: None,
    };
    NationalFields {
        split: Some(split_fee(100_000, &rules)),
        approximate: Some(ApproximateTaxes {
            federal_bps: 1_345,
            state_bps: 0,
            city_bps: 200,
        }),
        ..NationalFields::default()
    }
}

fn sample_taker() -> TakerData {
    TakerData {
        document_kind: "cnpj".to_owned(),
        document_digits: "99999999000191".to_owned(),
        name: "Cliente Modelo Ltda".to_owned(),
        email: Some("financeiro@cliente.test".to_owned()),
        address: None,
        personal_use: None,
        public_body_level: None,
        federal_state_company: None,
        csll_agreement: None,
    }
}

fn sample_emission_payload() -> NfseEmissionPayload {
    NfseEmissionPayload {
        environment: NfseEnvironment::Homologacao,
        issued_at_iso: "2027-01-05T14:30:00-03:00".to_owned(),
        competence_date: "2027-01-01".to_owned(),
        service_date: Some("2027-01-05".to_owned()),
        document_series: "00001".to_owned(),
        document_number: 1,
        municipality_ibge: IBGE_SAO_PAULO.to_owned(),
        issuer_cnpj: TEST_CNPJ.to_owned(),
        municipal_registration: Some("12345678".to_owned()),
        op_simp_nac: "1".to_owned(),
        reg_esp_trib: "0".to_owned(),
        taker: Some(sample_taker()),
        national_service_code: Some("171401".to_owned()),
        municipal_service_code: None,
        nbs_code: Some("113011000".to_owned()),
        ibscbs: Some(IbsCbsClassification {
            c_ind_op: "030101".to_owned(),
            cst: "000".to_owned(),
            c_class_trib: "000001".to_owned(),
        }),
        service_description: "Servicos advocaticios conforme fatura 2026-0001".to_owned(),
        service_gross_cents: 100_000,
        iss_retained: false,
        iss_rate_bps: None,
        irrf_cents: 0,
        csll_cents: 0,
        csrf_cents: 0,
        municipal_tax: Default::default(),
        national: national_fields(),
    }
}

#[tokio::test]
async fn sefin_provider_round_trips_emit_query_and_cancel_over_loopback_mtls() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let pfx = generate_ecnpj_pfx(TEST_CNPJ, "WirePass#2026");
    let cert = LoadedA1Certificate::open_async(
        SecretBytes::new(pfx.pfx_bytes),
        SecretBytes::from_string("WirePass#2026".to_owned()),
        fixed_now(),
    )
    .await
    .expect("open");

    let (port, handle) = spawn_mock_sefin_server(&pfx.ca_der, &pfx.ca_key_pem, 5).await;
    let base = format!("https://localhost:{port}/API/SefinNacional");
    let provider = SefinNacionalProvider::with_base_urls(base.clone(), base, Some(pfx.ca_der.clone()));

    let payload = sample_emission_payload();
    let dps_id = provider.deterministic_document_id(&payload).expect("dps id");
    let signed_xml = provider
        .build_and_sign_emission(&payload, &dps_id, &cert)
        .expect("sign dps");

    let emit_out = provider
        .emit_dps(EmitDpsRequest {
            environment: NfseEnvironment::Homologacao,
            dps_id: &dps_id,
            signed_xml: &signed_xml,
            cert: &cert,
        })
        .await
        .expect("emit");
    assert!(matches!(emit_out, EmitDpsOutcome::Authorized(ref n) if n.nfse_number.as_deref() == Some("20260001")));

    assert_query_and_cancel_round_trip(&provider, &dps_id, &cert).await;

    let received = handle.await.expect("server join");
    assert_eq!(received.len(), 5);
    assert_valid_xsd("tests/fixtures/nfse/xsd/1.02/DPS_v1.02.xsd", &received[0]);
    assert_valid_xsd("tests/fixtures/nfse/xsd/1.02/pedRegEvento_v1.02.xsd", &received[3]);
}

async fn assert_query_and_cancel_round_trip(
    provider: &SefinNacionalProvider,
    dps_id: &str,
    cert: &LoadedA1Certificate,
) {
    let query_out = provider
        .query_by_dps_id(QueryDpsRequest {
            environment: NfseEnvironment::Homologacao,
            dps_id,
            issuer_cnpj: TEST_CNPJ,
            issuer_im: Some("12345678"),
            document_series: "00001",
            document_number: 1,
            cert,
        })
        .await
        .expect("query");
    assert!(matches!(query_out, QueryDpsOutcome::Found(ref n) if n.access_key.as_deref() == Some(ACCESS_KEY)));
    assert_cancel_and_event_query_round_trip(provider, cert).await;
}

async fn assert_cancel_and_event_query_round_trip(provider: &SefinNacionalProvider, cert: &LoadedA1Certificate) {
    let cancel_out = provider
        .cancel_nfse(CancelNfseRequest {
            environment: NfseEnvironment::Homologacao,
            dps_id: "DPS355030821122233300018100001000000000000001",
            access_key: Some(ACCESS_KEY),
            nfse_number: Some("20260001"),
            issuer_cnpj: TEST_CNPJ,
            issuer_im: Some("12345678"),
            reason_code: "1",
            reason_text: "Erro de preenchimento identificado na conferencia",
            event_at_iso: "2026-12-22T15:00:00-03:00",
            cert,
        })
        .await
        .expect("cancel");
    assert!(matches!(cancel_out, CancelNfseOutcome::Cancelled { .. }));

    let ev_out = provider
        .query_cancellation_event(QueryCancellationRequest {
            environment: NfseEnvironment::Homologacao,
            dps_id: "DPS355030821122233300018100001000000000000001",
            access_key: Some(ACCESS_KEY),
            nfse_number: Some("20260001"),
            issuer_cnpj: TEST_CNPJ,
            issuer_im: Some("12345678"),
            cert,
        })
        .await
        .expect("query cancel event");
    assert!(matches!(ev_out, QueryCancellationOutcome::Cancelled { .. }));
}

#[tokio::test]
async fn sefin_wire_keeps_what_e0014_and_a_missing_document_prove_and_omits_missing_nfse_number() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let pfx = generate_ecnpj_pfx(TEST_CNPJ, "WireEdge#2026");
    let cert = LoadedA1Certificate::open_async(
        SecretBytes::new(pfx.pfx_bytes),
        SecretBytes::from_string("WireEdge#2026".to_owned()),
        fixed_now(),
    )
    .await
    .expect("open");

    let no_num_xml = "<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\"><infNFSe><dhProc>2026-12-22T14:31:00-03:00</dhProc></infNFSe></NFSe>";
    let no_num_b64 = gzip_base64_encode(no_num_xml).expect("gzip");
    let responses = vec![
        (
            400,
            json!({"erros": [{"codigo": "E0014", "descricao": "DPS ja existe"}]}).to_string(),
        ),
        (
            400,
            json!({"erros": [{"codigo": "E9999", "descricao": "CPF 123.456.789-09 e CNPJ 11222333000181 invalidos"}]})
                .to_string(),
        ),
        (429, json!({"message": "rate limited"}).to_string()),
        (200, json!({"chaveAcesso": ACCESS_KEY}).to_string()),
        (404, json!({"message": "not indexed yet"}).to_string()),
        (
            200,
            json!({"chaveAcesso": ACCESS_KEY, "nfseXmlGZipB64": no_num_b64}).to_string(),
        ),
    ];
    let (port, _handle) = spawn_scripted_sefin_server(&pfx.ca_der, &pfx.ca_key_pem, responses).await;
    let base = format!("https://localhost:{port}/API/SefinNacional");
    let provider = SefinNacionalProvider::with_base_urls(base.clone(), base, Some(pfx.ca_der.clone()));
    assert_sefin_edge_responses(&provider, &cert).await;
}

fn dummy_emit_req<'a>(cert: &'a LoadedA1Certificate) -> EmitDpsRequest<'a> {
    EmitDpsRequest {
        environment: NfseEnvironment::Homologacao,
        dps_id: "DPS355030821122233300018100001000000000000001",
        signed_xml: "<DPS/>",
        cert,
    }
}

/// The message about a note the authority has but did not return.
fn note_seen<T>(result: Result<T, NfseTransportError>) -> String {
    match result {
        Err(NfseTransportError::UnclearReply { code, message, .. }) if code == "NOTA_LOCALIZADA" => message,
        Err(other) => panic!("{other}"),
        Ok(_) => panic!("no note came back"),
    }
}

/// In order: `E0014`, a refusal that repeats a CPF and a CNPJ, HTTP 429, an access key whose document answers 404, and a note without a number.
async fn assert_sefin_edge_responses(provider: &SefinNacionalProvider, cert: &LoadedA1Certificate) {
    note_seen(provider.emit_dps(dummy_emit_req(cert)).await);
    let refused = provider.emit_dps(dummy_emit_req(cert)).await;
    assert!(
        matches!(&refused, Ok(EmitDpsOutcome::Rejected { message, .. })
            if message == "CPF [CPF oculto] e CNPJ [CNPJ oculto] invalidos"),
        "{refused:?}"
    );
    assert!(matches!(
        provider.emit_dps(dummy_emit_req(cert)).await,
        Err(NfseTransportError::Ambiguous(_))
    ));
    let q_res = provider
        .query_by_dps_id(QueryDpsRequest {
            environment: NfseEnvironment::Homologacao,
            dps_id: "DPS355030821122233300018100001000000000000001",
            issuer_cnpj: TEST_CNPJ,
            issuer_im: None,
            document_series: "00001",
            document_number: 1,
            cert,
        })
        .await;
    assert!(note_seen(q_res).contains(ACCESS_KEY));
    let emit_ok = provider
        .emit_dps(dummy_emit_req(cert))
        .await
        .expect("emit missing nNFSe");
    assert!(matches!(emit_ok, EmitDpsOutcome::Authorized(n) if n.nfse_number.is_none()));
}

pub(super) async fn spawn_scripted_sefin_server(
    ca_der: &[u8],
    ca_key_pem: &str,
    responses: Vec<(u16, String)>,
) -> (u16, tokio::task::JoinHandle<()>) {
    let acceptor = build_tls_acceptor(ca_der, ca_key_pem);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let handle = tokio::spawn(async move {
        for (status, body) in responses {
            let (stream, _) = listener.accept().await.expect("accept");
            let mut tls = acceptor.accept(stream).await.expect("tls");
            let _ = read_http_request(&mut tls).await;
            write_status_json_response(&mut tls, status, &body).await;
        }
    });
    (port, handle)
}

pub(super) fn build_tls_acceptor(ca_der: &[u8], ca_key_pem: &str) -> TlsAcceptor {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(ca_der.to_vec())).expect("add root");
    let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), Arc::clone(&provider))
        .build()
        .expect("verifier");
    let (server_cert, server_key) = generate_localhost_server_cert(ca_key_pem);
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("protocol versions")
        .with_client_cert_verifier(verifier)
        .with_single_cert(
            vec![CertificateDer::from(server_cert)],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(server_key)),
        )
        .expect("server config");
    TlsAcceptor::from(Arc::new(config))
}

async fn spawn_mock_sefin_server(
    ca_der: &[u8],
    ca_key_pem: &str,
    expected_requests: usize,
) -> (u16, tokio::task::JoinHandle<Vec<String>>) {
    let acceptor = build_tls_acceptor(ca_der, ca_key_pem);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let handle = tokio::spawn(async move {
        let mut decoded_payloads = Vec::new();
        for _ in 0..expected_requests {
            let (stream, _) = listener.accept().await.expect("accept");
            let mut tls = acceptor.accept(stream).await.expect("tls");
            let req = read_http_request(&mut tls).await;
            let (payload, resp_json) = handle_mock_sefin_request(&req);
            decoded_payloads.push(payload);
            write_json_response(&mut tls, &resp_json).await;
        }
        decoded_payloads
    });
    (port, handle)
}

pub(super) async fn read_http_request<S: AsyncReadExt + Unpin>(stream: &mut S) -> String {
    let mut data = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).await.expect("read");
        data.extend_from_slice(&chunk[..n]);
        if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let headers = String::from_utf8_lossy(&data[..header_end]);
    let content_len = headers
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while data.len() < header_end + content_len {
        let n = stream.read(&mut chunk).await.expect("read body");
        if n == 0 {
            break;
        }
        data.extend_from_slice(&chunk[..n]);
    }
    String::from_utf8_lossy(&data).into_owned()
}

fn handle_mock_sefin_request(raw: &str) -> (String, String) {
    let first_line = raw.lines().next().unwrap_or("");
    let body = raw.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
    let sample_nfse = "<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\"><infNFSe><nNFSe>20260001</nNFSe><dhProc>2026-12-22T14:31:00-03:00</dhProc></infNFSe></NFSe>";
    let nfse_b64 = gzip_base64_encode(sample_nfse).expect("gzip nfse");
    if first_line.starts_with("POST /API/SefinNacional/nfse ") {
        let parsed: Value = serde_json::from_str(body).expect("emit json");
        let dps_xml = gzip_base64_decode(parsed["dpsXmlGZipB64"].as_str().expect("b64")).expect("gunzip");
        let resp = json!({ "chaveAcesso": ACCESS_KEY, "nfseXmlGZipB64": nfse_b64 }).to_string();
        return (dps_xml, resp);
    }
    if first_line.starts_with("GET /API/SefinNacional/dps/") {
        return (String::new(), json!({ "chaveAcesso": ACCESS_KEY }).to_string());
    }
    if first_line.starts_with("GET /API/SefinNacional/nfse/") && first_line.contains("/eventos ") {
        let ev_xml = format!(
            "<evento><infEvento><chNFSe>{ACCESS_KEY}</chNFSe><cStat>135</cStat><e101101/></infEvento></evento>"
        );
        let ev_b64 = gzip_base64_encode(&ev_xml).expect("gzip ev");
        return (
            String::new(),
            json!({ "eventos": [{ "tipoEvento": "e101101", "eventoXmlGZipB64": ev_b64 }] }).to_string(),
        );
    }
    if first_line.starts_with("GET /API/SefinNacional/nfse/") {
        let resp = json!({ "chaveAcesso": ACCESS_KEY, "nfseXmlGZipB64": nfse_b64 }).to_string();
        return (String::new(), resp);
    }
    let parsed: Value = serde_json::from_str(body).expect("event json");
    let event_xml =
        gzip_base64_decode(parsed["pedidoRegistroEventoXmlGZipB64"].as_str().expect("b64")).expect("gunzip");
    let ev_xml =
        format!("<evento><infEvento><chNFSe>{ACCESS_KEY}</chNFSe><cStat>135</cStat><e101101/></infEvento></evento>");
    let ev_b64 = gzip_base64_encode(&ev_xml).expect("gzip ev");
    (event_xml, json!({ "eventoXmlGZipB64": ev_b64 }).to_string())
}

async fn write_json_response<S: AsyncWriteExt + Unpin>(stream: &mut S, body: &str) {
    write_status_json_response(stream, 200, body).await;
}

async fn write_status_json_response<S: AsyncWriteExt + Unpin>(stream: &mut S, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        429 => "Too Many Requests",
        _ => "Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.shutdown().await;
}
