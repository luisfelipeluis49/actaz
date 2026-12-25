//! Table-style provider routing tests, official XSD v1.02 schema validation, and DANFSe HTML tests (#439).

use std::io::Write;
use std::process::{Command, Stdio};

use app::services::certificates::{LoadedA1Certificate, SecretBytes, XmlSignatureAlgorithm, sign_xml_enveloped};
use app::services::nfse::danfse::{DanfseView, NoteAmounts, build_danfse_pdf_document};
use app::services::nfse::national_fields::ApproximateTaxes;
use app::services::nfse::provider::NfseEnvironment;
use app::services::nfse::routing::{
    IBGE_SAO_PAULO, MunicipalityConvenio, NfseProviderKind, ProviderRoute, ProviderRoutingInput, resolve_provider,
};
use app::services::nfse::xml::{
    CancelEventPayload, DpsPayload, IbsCbsClassification, TakerData, build_cancel_event_id, build_cancel_event_xml,
    build_dps_id, build_dps_xml, gzip_base64_decode, gzip_base64_encode,
};
use app::services::pdf::{self, FakePdfRenderer};
use laravel::time::Timestamp;

use crate::common::certs::generate_ecnpj_pfx;

const XSD_VALIDATE_PY: &str = r#"
import sys
from lxml import etree

xsd_path = sys.argv[1]
xml_bytes = sys.stdin.read().encode("utf-8")

schema = etree.XMLSchema(etree.parse(xsd_path))
doc = etree.fromstring(xml_bytes)
schema.assertValid(doc)
"#;

fn fixed_now() -> Timestamp {
    Timestamp::from_second(1_797_950_000).expect("valid timestamp")
}

type RoutingRow<'a> = (
    &'a str,
    Option<&'a str>,
    Option<&'a str>,
    MunicipalityConvenio,
    bool,
    bool,
    Option<NfseProviderKind>,
);

const ROUTING_TABLE: &[RoutingRow<'static>] = &[
    // São Paulo + Simples Nacional -> Sefin Nacional (Res. CGSN 191/2026 & IN SF/SUREM 13/2026)
    (
        "sociedade",
        Some(IBGE_SAO_PAULO),
        Some("3"),
        MunicipalityConvenio::EmissorProprio,
        false,
        false,
        Some(NfseProviderKind::SefinNacional),
    ),
    // Rio de Janeiro + Simples Nacional -> Sefin Nacional regardless of convenio
    (
        "sociedade",
        Some("3304557"),
        Some("3"),
        MunicipalityConvenio::Desconhecido,
        false,
        false,
        Some(NfseProviderKind::SefinNacional),
    ),
    // Curitiba non-Simples in Emissor Nacional municipality -> Sefin Nacional
    (
        "sociedade",
        Some("4106902"),
        Some("1"),
        MunicipalityConvenio::EmissorNacional,
        false,
        false,
        Some(NfseProviderKind::SefinNacional),
    ),
    // São Paulo non-Simples previously migrated from Simples -> Sefin Nacional
    (
        "sociedade",
        Some(IBGE_SAO_PAULO),
        Some("1"),
        MunicipalityConvenio::EmissorProprio,
        true,
        true,
        Some(NfseProviderKind::SefinNacional),
    ),
    // São Paulo non-Simples before PR 3 -> Unsupported (never silently sent to Sefin)
    (
        "sociedade",
        Some(IBGE_SAO_PAULO),
        Some("1"),
        MunicipalityConvenio::EmissorProprio,
        false,
        false,
        None,
    ),
    // São Paulo non-Simples once PR 3 registers provider -> SaoPaulo
    (
        "sociedade",
        Some(IBGE_SAO_PAULO),
        Some("1"),
        MunicipalityConvenio::EmissorProprio,
        false,
        true,
        Some(NfseProviderKind::SaoPaulo),
    ),
    // São Paulo signed the convênio too, and still issues for non-Simples firms: the convênio field must
    // not send them to Sefin, except the ones that migrated from Simples.
    (
        "sociedade",
        Some(IBGE_SAO_PAULO),
        Some("1"),
        MunicipalityConvenio::EmissorNacional,
        false,
        true,
        Some(NfseProviderKind::SaoPaulo),
    ),
    (
        "sociedade",
        Some(IBGE_SAO_PAULO),
        Some("1"),
        MunicipalityConvenio::EmissorNacional,
        true,
        true,
        Some(NfseProviderKind::SefinNacional),
    ),
    // Belo Horizonte non-Simples with unknown convenio -> Unsupported
    (
        "sociedade",
        Some("3106200"),
        Some("1"),
        MunicipalityConvenio::Desconhecido,
        false,
        true,
        None,
    ),
    // Missing IBGE or autonomous PF -> Unsupported
    (
        "sociedade",
        None,
        Some("3"),
        MunicipalityConvenio::Desconhecido,
        false,
        true,
        None,
    ),
    (
        "autonomo_pf",
        Some(IBGE_SAO_PAULO),
        Some("3"),
        MunicipalityConvenio::EmissorNacional,
        false,
        true,
        None,
    ),
];

#[test]
fn provider_routing_table_covers_sao_paulo_and_national_cases_without_defaults() {
    for (idx, &(legal_form, ibge, op_simp, convenio, migrated, sp_avail, expected)) in ROUTING_TABLE.iter().enumerate()
    {
        let route = resolve_provider(ProviderRoutingInput {
            legal_form,
            municipality_ibge: ibge,
            op_simp_nac: op_simp,
            municipality_convenio: convenio,
            formerly_simples_migrated: migrated,
            sao_paulo_provider_available: sp_avail,
        });
        assert_eq!(
            route.provider(),
            expected,
            "routing table case #{idx} failed: {route:?}"
        );
        if expected.is_none() {
            assert!(matches!(route, ProviderRoute::Unsupported { ref reason } if !reason.is_empty()));
        }
    }
}

#[tokio::test]
async fn signed_dps_and_cancel_event_xml_validate_against_official_v102_xsds() {
    let pfx = generate_ecnpj_pfx("11222333000181", "XsdTest#2026");
    let cert = LoadedA1Certificate::open_async(
        SecretBytes::new(pfx.pfx_bytes),
        SecretBytes::from_string("XsdTest#2026".to_owned()),
        fixed_now(),
    )
    .await
    .expect("open");

    assert_dps_valid_xsd(&cert);
    assert_cancel_event_valid_xsd(&cert);
}

/// Full rate and reduction, each with a normal and with a fixed ISS.
fn assert_dps_valid_xsd(cert: &LoadedA1Certificate) {
    let cases = [
        ("0", "000", "000001"),
        ("0", "200", "200052"),
        ("6", "000", "000001"),
        ("6", "200", "200052"),
    ];
    for (number, (reg_esp_trib, cst, class)) in (1..).zip(cases) {
        let id = build_dps_id("4106902", "11222333000181", "00001", number).expect("dps id");
        assert_eq!(id.len(), 45);
        let mut payload = sample_dps(&id, reg_esp_trib);
        payload.ibscbs.cst = cst.to_owned();
        payload.ibscbs.c_class_trib = class.to_owned();
        let xml = build_dps_xml(&payload).expect("dps xml");
        // E0588: a special regime excludes withholding. E0617: the note never carries the city's rate.
        let withheld = if reg_esp_trib == "0" { "2" } else { "1" };
        assert!(
            xml.contains(&format!("<tpRetISSQN>{withheld}</tpRetISSQN></tribMun>")),
            "{xml}"
        );
        let federal = "<piscofins><CST>00</CST><tpRetPisCofins>8</tpRetPisCofins></piscofins><vRetIRRF>150.00</vRetIRRF><vRetCSLL>100.00</vRetCSLL>";
        assert!(xml.contains(&format!("<tribFed>{federal}</tribFed>")), "{xml}");
        let codes = format!("<CST>{cst}</CST><cClassTrib>{class}</cClassTrib><gIBSCBS></gIBSCBS>");
        assert!(!xml.contains("<pAliq>") && xml.contains(&codes), "{xml}");
        let signed = sign_xml_enveloped(cert, &xml, &id, XmlSignatureAlgorithm::RsaSha256).expect("sign");
        assert_valid_xsd("tests/fixtures/nfse/xsd/1.02/DPS_v1.02.xsd", &signed);
    }
}

#[test]
fn a_gzip_bomb_is_refused() {
    // L1: 5 MiB of zeros compresses into a tiny gzip payload but exceeds MAX_UNPACKED_XML_BYTES (4 MiB)
    let huge = "A".repeat(5 * 1024 * 1024);
    let b64 = gzip_base64_encode(&huge).expect("compress");
    assert!(gzip_base64_decode(&b64).is_err(), "L1: gzip bomb must be refused");
}

fn assert_cancel_event_valid_xsd(cert: &LoadedA1Certificate) {
    // The random part of a 1.02 key may have letters (NT 009, item 2.17).
    let access_key = "355030822112223330001810000000001001261200000A7K00";
    let event_id = build_cancel_event_id(access_key);
    let cancel_xml = build_cancel_event_xml(&CancelEventPayload {
        environment: NfseEnvironment::Homologacao,
        event_at_iso: "2026-12-22T15:00:00-03:00".to_owned(),
        issuer_cnpj: "11222333000181".to_owned(),
        access_key: access_key.to_owned(),
        reason_code: "1".to_owned(),
        reason_text: "Erro no preenchimento da competencia da fatura".to_owned(),
    })
    .expect("cancel xml");
    let cancel_signed =
        sign_xml_enveloped(cert, &cancel_xml, &event_id, XmlSignatureAlgorithm::RsaSha256).expect("sign cancel");
    assert_valid_xsd("tests/fixtures/nfse/xsd/1.02/pedRegEvento_v1.02.xsd", &cancel_signed);
}

fn cancelled_test_note() -> DanfseView {
    DanfseView {
        environment: NfseEnvironment::Homologacao,
        status: "cancelada".to_owned(),
        nfse_number: "1001".to_owned(),
        access_key: "355030822112223330001810000000001001261200000A7K00".to_owned(),
        dps_id: build_dps_id(IBGE_SAO_PAULO, "11222333000181", "00001", 1).expect("dps id"),
        issued_on_br: "05/01/2027".to_owned(),
        competence_br: "01/2027".to_owned(),
        issuer_name: "Escritorio <Teste> & Associados".to_owned(),
        issuer_cnpj: "11222333000181".to_owned(),
        issuer_im: Some("12345678".to_owned()),
        municipality_ibge: IBGE_SAO_PAULO.to_owned(),
        taker_name: "Cliente Modelo Ltda".to_owned(),
        taker_document: "99.999.999/0001-91".to_owned(),
        service_code: "171401".to_owned(),
        service_description: "Honorarios advocaticios".to_owned(),
        amounts: NoteAmounts {
            service_cents: 93_473,
            cbs_cents: 6_465,
            ibs_cents: 62,
            iss_cents: 4_674,
            irrf_cents: 1_500,
            csll_cents: 0,
        },
        tax_regime_label: "Não Optante (Lucro Presumido / Real)".to_owned(),
        iss_fixo: false,
        total_taxes: "federais 13,45%, estaduais 0,00%, municipais 2,00%.".to_owned(),
        invoice_net_cents: None,
    }
}

#[tokio::test]
async fn danfse_pdf_renders_homologation_cancellation_url_and_escapes_html() {
    let view = cancelled_test_note();
    let renderer = FakePdfRenderer::new();
    let pdf_bytes = pdf::render(&*renderer, build_danfse_pdf_document(&view))
        .await
        .expect("render danfse pdf");
    assert!(pdf_bytes.starts_with(b"%PDF-"));
    let html = &renderer.pages()[0].html;
    assert!(html.contains("NFS-e SEM VALIDADE JURÍDICA"));
    assert!(html.contains("DOCUMENTO CANCELADO"));
    assert!(html.contains("Escritorio &lt;Teste&gt; &amp; Associados"));
    assert!(html.contains("https://www.producaorestrita.nfse.gov.br/ConsultaPublica/?tpc=1&amp;chave="));
    // Service value, CBS, IBS, the agreed fee, what the client withholds and what it pays.
    for amount in ["934,73", "64,65", "0,62", "1.000,00", "46,74", "15,00", "938,26"] {
        assert!(html.contains(amount), "{amount}: {html}");
    }
    assert!(!html.contains("<Teste>"));
    assert!(!html.contains("<thead"));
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

fn sample_dps(dps_id: &str, reg_esp_trib: &str) -> DpsPayload {
    DpsPayload {
        environment: NfseEnvironment::Homologacao,
        issued_at_iso: "2027-01-05T14:30:00-03:00".to_owned(),
        competence_date: "2027-01-01".to_owned(),
        dps_series: "00001".to_owned(),
        dps_number: 1,
        dps_id: dps_id.to_owned(),
        municipality_ibge: "4106902".to_owned(),
        issuer_cnpj: "11222333000181".to_owned(),
        municipal_registration: Some("12345678".to_owned()),
        reg_esp_trib: reg_esp_trib.to_owned(),
        taker: Some(sample_taker()),
        national_service_code: "171401".to_owned(),
        municipal_service_code: None,
        nbs_code: Some("113011000".to_owned()),
        ibscbs: IbsCbsClassification {
            c_ind_op: "030101".to_owned(),
            cst: "000".to_owned(),
            c_class_trib: "000001".to_owned(),
        },
        service_description: "Servicos advocaticios conforme fatura 2027-0001".to_owned(),
        service_cents: 934_730,
        iss_retained: true,
        irrf_cents: 15_000,
        csll_cents: 10_000,
        approximate: ApproximateTaxes {
            federal_bps: 1_345,
            state_bps: 0,
            city_bps: 200,
        },
        public_sale: None,
        taker_address: None,
    }
}

pub(super) fn assert_valid_xsd(xsd_path: &str, xml: &str) {
    let mut child = Command::new("python3")
        .args(["-c", XSD_VALIDATE_PY, xsd_path])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn python3");
    child.stdin.take().unwrap().write_all(xml.as_bytes()).expect("stdin");
    let out = child.wait_with_output().expect("wait");
    assert!(
        out.status.success(),
        "XSD validation against {xsd_path} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}
