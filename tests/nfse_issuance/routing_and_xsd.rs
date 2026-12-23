//! Table-style provider routing tests, official XSD v1.01 schema validation, and DANFSe HTML tests (#439).

use std::io::Write;
use std::process::{Command, Stdio};

use app::services::certificates::{LoadedA1Certificate, SecretBytes, XmlSignatureAlgorithm, sign_xml_enveloped};
use app::services::nfse::danfse::{DanfseView, build_danfse_pdf_document};
use app::services::nfse::provider::NfseEnvironment;
use app::services::nfse::routing::{
    IBGE_SAO_PAULO, MunicipalityConvenio, NfseProviderKind, ProviderRoute, ProviderRoutingInput, resolve_provider,
};
use app::services::nfse::xml::{
    CancelEventPayload, DpsPayload, IbsCbsClassification, TakerData, build_cancel_event_id, build_cancel_event_xml,
    build_dps_id, build_dps_xml, format_bps_rate, gzip_base64_decode, gzip_base64_encode,
};
use app::services::pdf::{self, FakePdfRenderer};
use laravel::time::Timestamp;

use crate::common::certs::generate_ecnpj_pfx;

const XSD_VALIDATE_PY: &str = r#"
import os, sys
from lxml import etree

xsd_path = sys.argv[1]
xml_bytes = sys.stdin.read().encode("utf-8")

# Official v1.01 tiposSimples_v1.01.xsd:161 uses PCRE anchors `^0{0,4}\d{1,5}$` on TSSerieDPS,
# which .NET accepts but strict W3C XSD 1.0 (libxml2) treats as literal '^'/'$' (fixed by RFB in v1.02).
# Keep the committed official XSD file verbatim and normalize only that single facet in memory.
class V101CompatResolver(etree.Resolver):
    def resolve(self, url, pubid, context):
        if url.endswith("tiposSimples_v1.01.xsd"):
            path = os.path.join(os.path.dirname(xsd_path), "tiposSimples_v1.01.xsd")
            text = open(path, "r", encoding="utf-8").read().replace(
                'value="^0{0,4}\\d{1,5}$"', 'value="[0-9]{1,4}|[0-8][0-9]{4}"'
            )
            return self.resolve_string(text, context)
        return None

parser = etree.XMLParser()
parser.resolvers.add(V101CompatResolver())
schema = etree.XMLSchema(etree.parse(xsd_path, parser))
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
async fn signed_dps_and_cancel_event_xml_validate_against_official_v101_xsds() {
    let pfx = generate_ecnpj_pfx("11222333000181", "XsdTest#2026");
    let cert = LoadedA1Certificate::open_async(
        SecretBytes::new(pfx.pfx_bytes),
        SecretBytes::from_string("XsdTest#2026".to_owned()),
        fixed_now(),
    )
    .await
    .expect("open");

    let sn_id = build_dps_id(IBGE_SAO_PAULO, "11222333000181", "00001", 1).expect("sn id");
    assert_eq!(sn_id.len(), 45);
    let sn_xml = build_dps_xml(&sample_dps(&sn_id, "3", Some("1"), "0", (false, 0, 0, 0))).expect("sn xml");
    let sn_signed = sign_xml_enveloped(&cert, &sn_xml, &sn_id, XmlSignatureAlgorithm::RsaSha256).expect("sign sn");
    assert_valid_xsd("tests/fixtures/nfse/xsd/1.01/DPS_v1.01.xsd", &sn_signed);

    assert_lp_and_sup_dps_valid_xsd(&cert);
    assert_cancel_event_valid_xsd(&cert);
}

fn assert_lp_and_sup_dps_valid_xsd(cert: &LoadedA1Certificate) {
    let lp_id = build_dps_id(IBGE_SAO_PAULO, "11222333000181", "00001", 2).expect("lp id");
    let mut lp_payload = sample_dps(&lp_id, "1", None, "0", (true, 200, 15000, 46500));
    lp_payload.ibscbs = Some(IbsCbsClassification {
        c_ind_op: "030101".to_owned(),
        cst: "000".to_owned(),
        c_class_trib: "000001".to_owned(),
    });
    let lp_xml = build_dps_xml(&lp_payload).expect("lp xml");
    assert!(
        lp_xml.contains("<vRetCSLL>465.00</vRetCSLL>"),
        "H7: CSRF sum in vRetCSLL"
    );
    assert!(lp_xml.contains("<tpRetPisCofins>3</tpRetPisCofins>"));
    assert!(!lp_xml.contains("<vPis>") && !lp_xml.contains("<vCofins>"));
    assert!(lp_xml.contains("<IBSCBS>") && lp_xml.contains("<cClassTrib>000001</cClassTrib>"));
    let lp_signed = sign_xml_enveloped(cert, &lp_xml, &lp_id, XmlSignatureAlgorithm::RsaSha256).expect("sign lp");
    assert_valid_xsd("tests/fixtures/nfse/xsd/1.01/DPS_v1.01.xsd", &lp_signed);

    let sup_id = build_dps_id(IBGE_SAO_PAULO, "11222333000181", "00001", 3).expect("sup id");
    let sup_xml = build_dps_xml(&sample_dps(&sup_id, "1", None, "6", (true, 500, 15000, 0))).expect("sup xml");
    assert!(!sup_xml.contains("<pAliq>") && sup_xml.contains("<tpRetISSQN>1</tpRetISSQN>"));
    let sup_signed = sign_xml_enveloped(cert, &sup_xml, &sup_id, XmlSignatureAlgorithm::RsaSha256).expect("sign sup");
    assert_valid_xsd("tests/fixtures/nfse/xsd/1.01/DPS_v1.01.xsd", &sup_signed);
}

#[test]
fn iss_rate_out_of_layout_range_and_gzip_bomb_are_refused() {
    assert_eq!(format_bps_rate(0).unwrap(), "0.00");
    assert_eq!(format_bps_rate(999).unwrap(), "9.99");
    assert!(format_bps_rate(1000).is_err(), "L2: 10.00% exceeds TSDec1V2");
    assert!(format_bps_rate(-1).is_err());

    // L1: 5 MiB of zeros compresses into a tiny gzip payload but exceeds MAX_UNPACKED_XML_BYTES (4 MiB)
    let huge = "A".repeat(5 * 1024 * 1024);
    let b64 = gzip_base64_encode(&huge).expect("compress");
    assert!(gzip_base64_decode(&b64).is_err(), "L1: gzip bomb must be refused");
}

fn assert_cancel_event_valid_xsd(cert: &LoadedA1Certificate) {
    let access_key = "35503082211222333000181000000000100126120000000010";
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
    assert_valid_xsd("tests/fixtures/nfse/xsd/1.01/pedRegEvento_v1.01.xsd", &cancel_signed);
}

#[tokio::test]
async fn danfse_pdf_renders_homologation_cancellation_url_and_escapes_html() {
    let view = DanfseView {
        environment: NfseEnvironment::Homologacao,
        status: "cancelada".to_owned(),
        nfse_number: "1001".to_owned(),
        access_key: "35503082211222333000181000000000100126120000000010".to_owned(),
        dps_id: build_dps_id(IBGE_SAO_PAULO, "11222333000181", "00001", 1).expect("dps id"),
        issued_on_br: "22/12/2026".to_owned(),
        competence_br: "12/2026".to_owned(),
        issuer_name: "Escritorio <Teste> & Associados".to_owned(),
        issuer_cnpj: "11222333000181".to_owned(),
        issuer_im: Some("12345678".to_owned()),
        municipality_ibge: IBGE_SAO_PAULO.to_owned(),
        taker_name: "Cliente Modelo Ltda".to_owned(),
        taker_document: "19.131.243/0001-97".to_owned(),
        service_code: "171401".to_owned(),
        service_description: "Honorarios advocaticios".to_owned(),
        gross_cents: 1_000_000,
        iss_cents: 0,
        irrf_cents: 0,
        csrf_cents: 0,
        net_cents: 1_000_000,
        tax_regime_label: "Simples Nacional (ME/EPP)".to_owned(),
        iss_fixo: false,
    };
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
    assert!(!html.contains("<Teste>"));
    assert!(!html.contains("<thead"));
}

fn sample_taker() -> TakerData {
    TakerData {
        document_kind: "cnpj".to_owned(),
        document_digits: "19131243000197".to_owned(),
        name: "Cliente Modelo Ltda".to_owned(),
        email: Some("financeiro@cliente.test".to_owned()),
        address: None,
        personal_use: None,
    }
}

fn sample_dps(
    dps_id: &str,
    op_simp_nac: &str,
    reg_ap: Option<&str>,
    reg_esp_trib: &str,
    taxes: (bool, i32, i64, i64),
) -> DpsPayload {
    DpsPayload {
        environment: NfseEnvironment::Homologacao,
        issued_at_iso: "2026-12-22T14:30:00-03:00".to_owned(),
        competence_date: "2026-12-01".to_owned(),
        dps_series: "00001".to_owned(),
        dps_number: 1,
        dps_id: dps_id.to_owned(),
        municipality_ibge: IBGE_SAO_PAULO.to_owned(),
        issuer_cnpj: "11222333000181".to_owned(),
        municipal_registration: Some("12345678".to_owned()),
        op_simp_nac: op_simp_nac.to_owned(),
        reg_ap_trib_sn: reg_ap.map(str::to_owned),
        reg_esp_trib: reg_esp_trib.to_owned(),
        taker: Some(sample_taker()),
        national_service_code: "171401".to_owned(),
        municipal_service_code: None,
        nbs_code: Some("113011000".to_owned()),
        ibscbs: None,
        public_body_payer: false,
        service_description: "Servicos advocaticios conforme fatura 2026-0001".to_owned(),
        service_gross_cents: 1_000_000,
        iss_retained: taxes.0,
        iss_rate_bps: (taxes.1 > 0).then_some(taxes.1),
        irrf_cents: taxes.2,
        csrf_cents: taxes.3,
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
