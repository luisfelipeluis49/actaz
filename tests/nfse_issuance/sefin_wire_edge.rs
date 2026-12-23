//! Re-check wire tests for `SefinNacionalProvider`: #15 strict event XML & `"erros": null`,
//! #6 missing `dhProc`, 2 MiB JSON limit, and 401/409/500/unreadable-200 transport handling (#439).

use app::services::certificates::{LoadedA1Certificate, SecretBytes};
use app::services::nfse::provider::{
    EmitDpsOutcome, EmitDpsRequest, NfseEnvironment, NfseProvider, NfseTransportError, QueryCancellationOutcome,
    QueryCancellationRequest,
};
use app::services::nfse::sefin::{MAX_SEFIN_JSON_BYTES, SefinNacionalProvider};
use app::services::nfse::xml::gzip_base64_encode;
use laravel::time::Timestamp;
use serde_json::json;

use crate::common::certs::generate_ecnpj_pfx;

use super::sefin_wire::spawn_scripted_sefin_server;

const TEST_CNPJ: &str = "11222333000181";
/// Deliberately contains `"101101"` inside the access key digits to prove #15 never matches substring!
const KEY_WITH_101101: &str = "35503082211222333000181000010110100126120000000010";
const OTHER_KEY: &str = "35503082211222333000181000099999900126120000000099";

fn fixed_now() -> Timestamp {
    Timestamp::from_second(1_797_950_000).expect("valid timestamp")
}

fn emit_req<'a>(cert: &'a LoadedA1Certificate) -> EmitDpsRequest<'a> {
    EmitDpsRequest {
        environment: NfseEnvironment::Homologacao,
        dps_id: "DPS355030821122233300018100001000000000000001",
        signed_xml: "<DPS/>",
        cert,
    }
}

fn cancel_query_req<'a>(cert: &'a LoadedA1Certificate) -> QueryCancellationRequest<'a> {
    QueryCancellationRequest {
        environment: NfseEnvironment::Homologacao,
        access_key: Some(KEY_WITH_101101),
        nfse_number: Some("20260001"),
        issuer_cnpj: TEST_CNPJ,
        issuer_im: None,
        cert,
    }
}

#[tokio::test]
async fn sefin_wire_enforces_2mib_limit_and_401_409_500_unreadable_200_ambiguous() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let pfx = generate_ecnpj_pfx(TEST_CNPJ, "WireCap#2026");
    let cert = LoadedA1Certificate::open_async(
        SecretBytes::new(pfx.pfx_bytes),
        SecretBytes::from_string("WireCap#2026".to_owned()),
        fixed_now(),
    )
    .await
    .expect("open");

    let oversized = format!("{{\"pad\":\"{}\"}}", "a".repeat(MAX_SEFIN_JSON_BYTES + 128));
    let no_date_b64 = gzip_base64_encode("<NFSe><infNFSe><nNFSe>1</nNFSe></infNFSe></NFSe>").expect("gz");
    let responses = vec![
        (401, json!({"message": "unauthorized"}).to_string()),
        (409, json!({"message": "conflict"}).to_string()),
        (500, json!({"message": "internal error"}).to_string()),
        (200, "not-valid-json{{{".to_owned()),
        (200, oversized),
        (
            200,
            json!({"chaveAcesso": KEY_WITH_101101, "nfseXmlGZipB64": no_date_b64}).to_string(),
        ),
    ];
    let (port, _handle) = spawn_scripted_sefin_server(&pfx.ca_der, &pfx.ca_key_pem, responses).await;
    let base = format!("https://localhost:{port}/API/SefinNacional");
    let provider = SefinNacionalProvider::with_base_urls(base.clone(), base, Some(pfx.ca_der));

    for label in ["401", "409", "500", "unreadable 200", ">2 MiB JSON", "missing dhProc"] {
        let res = provider.emit_dps(emit_req(&cert)).await;
        assert!(
            matches!(res, Err(NfseTransportError::Ambiguous(_))),
            "expected Ambiguous for {label}, got {res:?}"
        );
    }
}

#[tokio::test]
async fn sefin_wire_handles_null_erros_and_strict_cancel_event_xml_parsing() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let pfx = generate_ecnpj_pfx(TEST_CNPJ, "WireEv#2026");
    let cert = LoadedA1Certificate::open_async(
        SecretBytes::new(pfx.pfx_bytes),
        SecretBytes::from_string("WireEv#2026".to_owned()),
        fixed_now(),
    )
    .await
    .expect("open");

    let responses = build_event_and_null_erros_responses();
    let (port, _handle) = spawn_scripted_sefin_server(&pfx.ca_der, &pfx.ca_key_pem, responses).await;
    let base = format!("https://localhost:{port}/API/SefinNacional");
    let provider = SefinNacionalProvider::with_base_urls(base.clone(), base, Some(pfx.ca_der));

    assert_null_erros_and_event_outcomes(&provider, &cert).await;
}

fn build_event_and_null_erros_responses() -> Vec<(u16, String)> {
    let ok_xml = "<NFSe><infNFSe><nNFSe>42</nNFSe><dhProc>2026-12-22T14:30:00-03:00</dhProc></infNFSe></NFSe>";
    let non_cancel_xml =
        format!("<evento><infEvento><chNFSe>{KEY_WITH_101101}</chNFSe><e105102/></infEvento></evento>");
    let wrong_key_xml = format!("<evento><infEvento><chNFSe>{OTHER_KEY}</chNFSe><e101101/></infEvento></evento>");
    let valid_cancel_xml =
        format!("<evento><infEvento><chNFSe>{KEY_WITH_101101}</chNFSe><e101101/></infEvento></evento>");
    vec![
        (
            200,
            json!({"chaveAcesso": KEY_WITH_101101, "nfseXmlGZipB64": gzip_base64_encode(ok_xml).unwrap(), "erros": null})
                .to_string(),
        ),
        (
            200,
            json!({"eventos": [{"eventoXmlGZipB64": gzip_base64_encode(&non_cancel_xml).unwrap()}]}).to_string(),
        ),
        (
            200,
            json!({"eventos": [{"eventoXmlGZipB64": gzip_base64_encode(&wrong_key_xml).unwrap()}]}).to_string(),
        ),
        (200, json!({"eventos": [{}]}).to_string()),
        (
            200,
            json!({"eventos": [{"eventoXmlGZipB64": gzip_base64_encode(&valid_cancel_xml).unwrap()}]}).to_string(),
        ),
    ]
}

async fn assert_null_erros_and_event_outcomes(provider: &SefinNacionalProvider, cert: &LoadedA1Certificate) {
    let ok = provider.emit_dps(emit_req(cert)).await.expect("null erros 200");
    assert!(matches!(ok, EmitDpsOutcome::Authorized(_)));

    // Non-cancel event whose chNFSe happens to contain "101101" must NOT match cancellation (#15)
    let non_cancel = provider
        .query_cancellation_event(cancel_query_req(cert))
        .await
        .expect("non-cancel");
    assert_eq!(non_cancel, QueryCancellationOutcome::NotFound);

    // Cancel event for a DIFFERENT chNFSe must be Ambiguous (#15)
    assert!(matches!(
        provider.query_cancellation_event(cancel_query_req(cert)).await,
        Err(NfseTransportError::Ambiguous(_))
    ));

    // Event entry without XML must be Ambiguous, never NotFound (#15)
    assert!(matches!(
        provider.query_cancellation_event(cancel_query_req(cert)).await,
        Err(NfseTransportError::Ambiguous(_))
    ));

    // Valid e101101 with matching chNFSe returns Cancelled (#15)
    let ok_cancel = provider
        .query_cancellation_event(cancel_query_req(cert))
        .await
        .expect("valid cancel");
    assert!(matches!(ok_cancel, QueryCancellationOutcome::Cancelled { .. }));
}
