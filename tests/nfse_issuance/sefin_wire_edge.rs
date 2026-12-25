//! Re-check wire tests for `SefinNacionalProvider`: #15 strict event XML & `"erros": null`,
//! #6 missing `dhProc`, 2 MiB JSON limit, and 401/409/500/unreadable-200 transport handling (#439).

use app::services::certificates::{LoadedA1Certificate, SecretBytes};
use app::services::nfse::provider::{
    CancelNfseRequest, EmitDpsOutcome, EmitDpsRequest, NfseEnvironment, NfseProvider, NfseTransportError,
    QueryCancellationOutcome, QueryCancellationRequest,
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
        dps_id: "DPS355030821122233300018100001000000000000001",
        access_key: Some(KEY_WITH_101101),
        nfse_number: Some("20260001"),
        issuer_cnpj: TEST_CNPJ,
        issuer_im: None,
        cert,
    }
}

#[tokio::test]
async fn sefin_wire_enforces_2mib_limit_and_401_409_500_unreadable_200_ambiguous() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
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
    assert_ambiguous_emits_and_missing_date_authorized(&provider, &cert).await;
}

async fn assert_ambiguous_emits_and_missing_date_authorized(
    provider: &SefinNacionalProvider,
    cert: &LoadedA1Certificate,
) {
    for label in ["401", "409", "500", "unreadable 200", ">2 MiB JSON"] {
        let res = provider.emit_dps(emit_req(cert)).await;
        assert!(
            matches!(res, Err(NfseTransportError::Ambiguous(_))),
            "expected Ambiguous for {label}, got {res:?}"
        );
    }
    let missing_date = provider
        .emit_dps(emit_req(cert))
        .await
        .expect("M4: must not throw away");
    match missing_date {
        EmitDpsOutcome::Authorized(note) => {
            assert_eq!(note.access_key.as_deref(), Some(KEY_WITH_101101));
            assert!(note.issued_at.is_none() && note.issued_on_date.is_none());
            assert!(note.xml.contains("<nNFSe>1</nNFSe>"));
        }
        other => panic!("M4: expected Authorized with missing date, got {other:?}"),
    }
}

#[tokio::test]
async fn sefin_wire_cancel_post_rejects_non_cancel_or_wrong_key_2xx_as_ambiguous() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let pfx = generate_ecnpj_pfx(TEST_CNPJ, "WireF6#2026");
    let cert = LoadedA1Certificate::open_async(
        SecretBytes::new(pfx.pfx_bytes),
        SecretBytes::from_string("WireF6#2026".to_owned()),
        fixed_now(),
    )
    .await
    .expect("open");

    let responses = build_bad_cancel_post_responses();
    let (port, _handle) = spawn_scripted_sefin_server(&pfx.ca_der, &pfx.ca_key_pem, responses).await;
    let base = format!("https://localhost:{port}/API/SefinNacional");
    let provider = SefinNacionalProvider::with_base_urls(base.clone(), base, Some(pfx.ca_der));
    assert_cancel_post_ambiguous(&provider, &cert).await;
}

fn build_bad_cancel_post_responses() -> Vec<(u16, String)> {
    let bare_xml = "<evento><infEvento><cStat>135</cStat></infEvento></evento>";
    let non_cancel = format!("<evento><infEvento><chNFSe>{KEY_WITH_101101}</chNFSe><e105102/></infEvento></evento>");
    let wrong_key = format!("<evento><infEvento><chNFSe>{OTHER_KEY}</chNFSe><e101101/></infEvento></evento>");
    vec![
        (
            200,
            json!({"eventoXmlGZipB64": gzip_base64_encode(bare_xml).unwrap()}).to_string(),
        ),
        (
            200,
            json!({"eventoXmlGZipB64": gzip_base64_encode(&non_cancel).unwrap()}).to_string(),
        ),
        (
            200,
            json!({"eventoXmlGZipB64": gzip_base64_encode(&wrong_key).unwrap()}).to_string(),
        ),
    ]
}

async fn assert_cancel_post_ambiguous(provider: &SefinNacionalProvider, cert: &LoadedA1Certificate) {
    for label in ["bare 2xx XML", "non-cancel e105102", "wrong chNFSe"] {
        let res = provider
            .cancel_nfse(CancelNfseRequest {
                environment: NfseEnvironment::Homologacao,
                dps_id: "DPS355030821122233300018100001000000000000001",
                access_key: Some(KEY_WITH_101101),
                nfse_number: Some("20260001"),
                issuer_cnpj: TEST_CNPJ,
                issuer_im: None,
                reason_code: "1",
                reason_text: "Verificacao estrita do evento de cancelamento",
                event_at_iso: "2026-12-22T15:00:00-03:00",
                cert,
            })
            .await;
        assert!(
            matches!(res, Err(NfseTransportError::Ambiguous(_))),
            "F6: {label} must be Ambiguous, got {res:?}"
        );
    }
}

#[tokio::test]
async fn sefin_wire_handles_null_erros_and_strict_cancel_event_xml_parsing() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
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
    // `e105105`: the tax office refused a cancellation request, so the note is still valid.
    let non_cancel_xml =
        format!("<evento><infEvento><chNFSe>{KEY_WITH_101101}</chNFSe><e105105/></infEvento></evento>");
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
