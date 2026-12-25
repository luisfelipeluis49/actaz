//! What the national event lookup proves about a note: which events end it, and which answers prove nothing
//! (#459).

use app::services::certificates::{LoadedA1Certificate, SecretBytes};
use app::services::nfse::provider::{
    EmitDpsOutcome, EmitDpsRequest, NfseEnvironment, NfseProvider, NfseTransportError, QueryCancellationOutcome,
    QueryCancellationRequest,
};
use app::services::nfse::sefin::SefinNacionalProvider;
use app::services::nfse::xml::gzip_base64_encode;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::common::certs::generate_ecnpj_pfx;

use super::lifecycle_and_http::TEST_CNPJ;
use super::sefin_wire::spawn_scripted_sefin_server;

const KEY: &str = "355030822112223330001810000101101001261200000A7K00";
const DPS_ID: &str = "DPS355030821122233300018100001000000000000001";

/// A provider that talks to a server on this machine, which gives these answers in order.
async fn scripted(replies: Vec<(u16, String)>) -> (SefinNacionalProvider, LoadedA1Certificate) {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let pfx = generate_ecnpj_pfx(TEST_CNPJ, "WireEv#459");
    let cert = LoadedA1Certificate::open_async(
        SecretBytes::new(pfx.pfx_bytes),
        SecretBytes::from_string("WireEv#459".to_owned()),
        Timestamp::from_second(1_797_950_000).expect("valid timestamp"),
    )
    .await
    .expect("open");
    let (port, _server) = spawn_scripted_sefin_server(&pfx.ca_der, &pfx.ca_key_pem, replies).await;
    let base = format!("https://localhost:{port}/API/SefinNacional");
    let provider = SefinNacionalProvider::with_base_urls(base.clone(), base, Some(pfx.ca_der));
    (provider, cert)
}

async fn look_up(
    provider: &SefinNacionalProvider,
    cert: &LoadedA1Certificate,
) -> Result<QueryCancellationOutcome, NfseTransportError> {
    let request = QueryCancellationRequest {
        environment: NfseEnvironment::Homologacao,
        dps_id: DPS_ID,
        access_key: Some(KEY),
        nfse_number: Some("20260001"),
        issuer_cnpj: TEST_CNPJ,
        issuer_im: None,
        cert,
    };
    provider.query_cancellation_event(request).await
}

fn event_xml(event: &str) -> String {
    format!("<evento><infEvento><chNFSe>{KEY}</chNFSe>{event}</infEvento></evento>")
}

fn listed(events: &[&str]) -> (u16, String) {
    let entries: Vec<Value> = events
        .iter()
        .map(|event| json!({ "eventoXmlGZipB64": gzip_base64_encode(&event_xml(event)).expect("gzip") }))
        .collect();
    (200, json!({ "eventos": entries }).to_string())
}

#[tokio::test]
async fn every_event_that_ends_a_note_is_recognised() {
    let substitute = "4".repeat(50);
    let substitution = format!("<e105102><chSubstituta>{substitute}</chSubstituta></e105102>");
    let (provider, cert) = scripted(vec![
        listed(&["<e101101/>"]),
        listed(&["<e105104/>"]),
        listed(&["<e105105/>", "<e305101/>"]),
        listed(&[&substitution]),
        listed(&["<e105102/>"]),
    ])
    .await;
    for event in ["e101101", "e105104", "e305101"] {
        let expected = QueryCancellationOutcome::Cancelled {
            event_xml: event_xml(&format!("<{event}/>")),
        };
        assert_eq!(look_up(&provider, &cert).await, Ok(expected), "{event}");
    }
    for (xml, substitute_key) in [(substitution.as_str(), Some(substitute)), ("<e105102/>", None)] {
        let expected = QueryCancellationOutcome::Replaced {
            event_xml: event_xml(xml),
            substitute_key,
        };
        assert_eq!(look_up(&provider, &cert).await, Ok(expected));
    }
}

/// A refused request for analysis and a block do not end a note, although a block names other events.
#[tokio::test]
async fn other_events_leave_the_note_valid() {
    let block = "<e305102><codEvento>e101101</codEvento></e305102>";
    let (provider, cert) = scripted(vec![listed(&["<e105105/>"]), listed(&[block]), listed(&[])]).await;
    for case in ["refused analysis", "block", "empty list"] {
        let found = look_up(&provider, &cert).await;
        assert_eq!(found, Ok(QueryCancellationOutcome::NotFound), "{case}");
    }
}

#[tokio::test]
async fn an_answer_without_a_known_list_of_events_proves_nothing() {
    let bodies = [
        json!({}),
        json!({ "eventos": null }),
        json!({ "mensagem": "Processado" }),
        json!({ "eventos": [{ "eventoXmlGZipB64": gzip_base64_encode("<evento/>").expect("gzip") }] }),
    ];
    let replies = bodies.iter().map(|body| (200, body.to_string())).collect();
    let (provider, cert) = scripted(replies).await;
    for body in &bodies {
        let found = look_up(&provider, &cert).await;
        assert!(
            matches!(found, Err(NfseTransportError::Ambiguous(_))),
            "{body}: {found:?}"
        );
    }
}

#[tokio::test]
async fn an_unreadable_processing_date_leaves_the_emission_date() {
    let xml = "<NFSe><infNFSe><nNFSe>7</nNFSe><dhProc>ontem</dhProc><DPS><infDPS><dhEmi>2026-12-21T23:30:00-04:00</dhEmi></infDPS></DPS></infNFSe></NFSe>";
    let body = json!({ "chaveAcesso": KEY, "nfseXmlGZipB64": gzip_base64_encode(xml).expect("gzip") });
    let (provider, cert) = scripted(vec![(201, body.to_string())]).await;
    let request = EmitDpsRequest {
        environment: NfseEnvironment::Homologacao,
        dps_id: DPS_ID,
        signed_xml: "<DPS/>",
        cert: &cert,
    };
    let Ok(EmitDpsOutcome::Authorized(note)) = provider.emit_dps(request).await else {
        panic!("expected an authorized note");
    };
    assert_eq!(note.issued_on_date.as_deref(), Some("2026-12-21"));
    assert!(note.issued_at.is_some());
}
