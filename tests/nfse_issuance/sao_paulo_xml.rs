//! São Paulo messages: the manual's signature texts, and an independent check of what ActaZ signs (#439).

use std::io::Write;
use std::process::{Command, Stdio};

use app::services::certificates::LoadedA1Certificate;
use app::services::nfse::provider::{
    CancelNfseRequest, NfseEmissionPayload, NfseEnvironment, NfseProvider, NfseTransportError, QueryDpsRequest,
};
use app::services::nfse::sao_paulo::SaoPauloNfseProvider;
use app::services::nfse::sao_paulo::rps_key::RpsKey;
use app::services::nfse::sao_paulo::signature_text::{
    RpsSignatureFields, TakerKind, cancellation_signature_text, rps_signature_text,
};
use app::services::nfse::sao_paulo::text::{to_city_multiline, to_city_text};
use app::services::nfse::{FixedIssForm, PublicSale};

use crate::certificates::xmldsig::verify_xmldsig_independently;

use super::lifecycle_and_http::TEST_CNPJ;
use super::routing_and_xsd::assert_valid_xsd;
use super::sao_paulo_city::{
    MockCity, Note, cancel_accepted, emission_payload, found, signed_lot, split_of, test_certificate,
};

type Change = fn(&mut NfseEmissionPayload);

/// Manual v3.4.2, p. 57 (layout v2).
#[test]
fn rps_signature_text_matches_the_manual_example() {
    let fields = RpsSignatureFields {
        registration: 123_456_789_012,
        series: "RTNT",
        number: 1,
        issue_date: "2026-01-01",
        taxation: 'T',
        iss_retained: false,
        amount_cents: 2_050_000,
        deductions_cents: 500_000,
        service_code: "2658",
        taker_kind: TakerKind::Cpf,
        taker_document: "13167474254",
    };
    assert_eq!(
        rps_signature_text(&fields).expect("text"),
        "123456789012RTNT 00000000000120260101TNN00000000205000000000000050000002658100013167474254"
    );
    let older = RpsSignatureFields {
        registration: 31_000_000,
        series: "OL03",
        issue_date: "2007-01-03",
        ..fields.clone()
    };
    // Manual, p. 54: the example of layout v1 without an intermediary has the same columns.
    assert_eq!(
        rps_signature_text(&older).expect("text"),
        "000031000000OL03 00000000000120070103TNN00000000205000000000000050000002658100013167474254"
    );
    let too_wide = RpsSignatureFields {
        service_code: "265800",
        ..fields
    };
    assert!(
        rps_signature_text(&too_wide).is_err(),
        "a cut value would sign another note"
    );
}

/// Manual v3.4.2, p. 73.
#[test]
fn cancellation_signature_text_matches_the_manual_example() {
    assert_eq!(
        cancellation_signature_text(31_000_000, 9).expect("text"),
        "31000000000000000009"
    );
    assert!(cancellation_signature_text(123_456_789, 9).is_err());
}

#[test]
fn rps_key_survives_the_document_id_and_refuses_what_the_city_cannot_hold() {
    let key = RpsKey::new("1.234.567-8", "00001", 42).expect("key");
    assert_eq!(key.document_id(), "RPS00001234567800001000000000042");
    assert_eq!(RpsKey::from_document_id(&key.document_id()).expect("same key"), key);
    let short = RpsKey::new("123", "A1", 7).expect("key");
    assert_eq!(RpsKey::from_document_id(&short.document_id()).expect("same key"), short);
    for (registration, series, number) in [
        ("123456789", "1", 1),
        ("", "1", 1),
        ("0", "1", 1),
        ("12A", "1", 1),
        ("123", "", 1),
        ("123", "123456", 1),
        ("123", "1", 0),
    ] {
        assert!(RpsKey::new(registration, series, number).is_err());
    }
    assert!(RpsKey::from_document_id("DPS355030821122233300018100001000000000000001").is_err());
}

#[test]
fn text_is_reduced_to_what_the_city_accepts_and_the_rest_is_reported() {
    let sent = to_city_multiline("Honorários – “êxito”\n  Fatura  12… ");
    assert_eq!(sent.text, "Honorários - \"êxito\"|Fatura 12...");
    assert!(sent.unsupported.is_empty());
    assert_eq!(to_city_text("Valor em € e ✓").unsupported, vec!['€', '✓']);
}

#[tokio::test]
async fn signed_lot_passes_an_independent_check_and_keeps_the_schema_order() {
    let (_, cert) = test_certificate().await;
    let (id, xml) = signed_lot(NfseEnvironment::Homologacao, &cert);
    assert_eq!(id, "RPS00001234567800001000000000001");
    assert!(
        !xml.starts_with("<?xml"),
        "the message travels inside a SOAP text field"
    );
    verify_xmldsig_independently(&xml, "", "sha1");
    assert_city_schema("PedidoEnvioLoteRPS_v02.xsd", &xml);

    let doc = roxmltree::Document::parse(&xml).expect("lot");
    let rps = child(doc.root_element(), "RPS");
    let names: Vec<&str> = elements(rps).map(|node| node.tag_name().name()).collect();
    assert_eq!(names.join(" "), RPS_ORDER);
    verify_rsa_sha1(
        &xml,
        child(rps, "Assinatura").text().expect("signature"),
        concat!(
            "00001234567800001000000000001",
            "20270305TNS000000000100000000000000000000",
            "03220299999999000191"
        ),
    );
    assert_amounts(rps);
    for absent in ["934.73", "46.74", "64.65", "ValorInicialCobrado"] {
        assert!(!xml.contains(absent), "{absent}");
    }
}

const RPS_ORDER: &str = "Assinatura ChaveRPS TipoRPS DataEmissao StatusRPS TributacaoRPS ValorDeducoes ValorPIS ValorCOFINS ValorINSS ValorIR ValorCSLL CodigoServico AliquotaServicos ISSRetido CPFCNPJTomador RazaoSocialTomador EnderecoTomador EmailTomador Discriminacao RetencaoPisCofins ValorFinalCobrado ValorIPI ExigibilidadeSuspensa NBS cLocPrestacao IBSCBS";

/// The client pays exactly the fee: no service value, CBS, IBS or ISS amount leaves ActaZ.
fn assert_amounts(rps: roxmltree::Node<'_, '_>) {
    for (name, value) in [
        ("DataEmissao", "2027-03-05"),
        ("ValorPIS", "0"),
        ("ValorCOFINS", "0"),
        ("ValorIR", "15.00"),
        ("ValorCSLL", "10.00"),
        ("RetencaoPisCofins", "8"),
        ("AliquotaServicos", "0.05"),
        ("ISSRetido", "true"),
        ("ValorFinalCobrado", "1000.00"),
        ("RazaoSocialTomador", "Empresa \"Tomadora\" & Filhos Ltda"),
        ("Discriminacao", "Honorários advocatícios|Fatura 2027-0001 - março"),
    ] {
        assert_eq!(child(rps, name).text(), Some(value), "{name}");
    }
}

/// The messages of one lookup and one cancellation, as the played city received them.
async fn lookup_and_cancellation_messages() -> Vec<String> {
    let (pfx, cert) = test_certificate().await;
    let cancelled = Note {
        status: "C",
        ..Note::default()
    };
    let city = MockCity::start(
        &pfx,
        vec![found(&[Note::default()]), cancel_accepted(), found(&[cancelled])],
    )
    .await;
    let (provider, environment) = (city.released(), NfseEnvironment::Producao);
    let (id, _) = signed_lot(environment, &cert);
    let lookup = QueryDpsRequest {
        environment,
        dps_id: &id,
        issuer_cnpj: TEST_CNPJ,
        issuer_im: None,
        document_series: "00001",
        document_number: 1,
        cert: &cert,
    };
    provider.query_by_dps_id(lookup).await.expect("lookup");
    let cancellation = CancelNfseRequest {
        environment,
        dps_id: &id,
        access_key: None,
        nfse_number: Some("321"),
        issuer_cnpj: TEST_CNPJ,
        issuer_im: None,
        reason_code: "1",
        reason_text: "Erro de preenchimento identificado",
        event_at_iso: "2027-03-05T15:00:00-03:00",
        cert: &cert,
    };
    provider.cancel_nfse(cancellation).await.expect("cancellation");
    city.calls().into_iter().map(|call| call.message).collect()
}

#[tokio::test]
async fn signed_lookup_and_cancellation_pass_an_independent_check() {
    let messages = lookup_and_cancellation_messages().await;
    let schemas = [
        "PedidoConsultaNFe_v02.xsd",
        "PedidoCancelamentoNFe_v02.xsd",
        "PedidoConsultaNFe_v02.xsd",
    ];
    assert_eq!(messages.len(), schemas.len());
    for (message, schema) in messages.iter().zip(schemas) {
        verify_xmldsig_independently(message, "", "sha1");
        assert_city_schema(schema, message);
    }
    let request = roxmltree::Document::parse(&messages[1]).expect("cancellation");
    let detail = child(request.root_element(), "Detalhe");
    let signature = child(detail, "AssinaturaCancelamento").text().expect("signature");
    verify_rsa_sha1(&messages[1], signature, "12345678000000000321");
}

fn set_level(payload: &mut NfseEmissionPayload, level: Option<&str>) {
    payload.taker.as_mut().expect("taker").public_body_level = level.map(str::to_owned);
}

const EARLIER_NOTE: &str = "35503081211222333000181000000000032127030000000017";

/// A changed payload as a signed lot, checked against the city's schema.
fn valid_lot(cert: &LoadedA1Certificate, change: impl Fn(&mut NfseEmissionPayload)) -> String {
    let provider = SaoPauloNfseProvider::new();
    let mut payload = emission_payload(NfseEnvironment::Producao);
    change(&mut payload);
    let id = provider.deterministic_document_id(&payload).expect("document id");
    let xml = provider
        .build_and_sign_emission(&payload, &id, cert)
        .expect("signed lot");
    assert_city_schema("PedidoEnvioLoteRPS_v02.xsd", &xml);
    xml
}

#[tokio::test]
async fn a_note_without_withheld_taxes_says_so() {
    let (_, cert) = test_certificate().await;
    let xml = valid_lot(&cert, |p| {
        (p.csll_cents, p.irrf_cents, p.iss_retained) = (0, 0, false);
    });
    for part in [
        "<ValorCSLL>0.00</ValorCSLL>",
        "<RetencaoPisCofins>0</RetencaoPisCofins>",
        "<ISSRetido>false</ISSRetido>",
    ] {
        assert!(xml.contains(part), "{part}");
    }
    assert!(!xml.contains("tpOper") && !xml.contains("tpEnteGov"));
}

/// Kinds 2 and 3 speak of a supply and a payment at different times, and name the earlier note.
#[tokio::test]
async fn a_public_purchase_follows_the_layout() {
    let (_, cert) = test_certificate().await;
    let reference = format!("<gRefNFSe><refNFSe>{EARLIER_NOTE}</refNFSe></gRefNFSe>");
    for (level, kind) in [("1", "1"), ("2", "2"), ("3", "3"), ("4", "4"), ("4", "5")] {
        let key = matches!(kind, "2" | "3").then(|| EARLIER_NOTE.to_owned());
        let expected_reference = key.as_ref().map_or("", |_| reference.as_str());
        let xml = valid_lot(&cert, |p| {
            set_level(p, Some(level));
            p.national.split = Some(split_of(Some(500), Some(level)));
            p.national.public_sale = Some(PublicSale {
                level: level.to_owned(),
                kind: kind.to_owned(),
                reference_key: key.clone(),
            });
        });
        let group = format!(
            "<cIndOp>100301</cIndOp><tpOper>{kind}</tpOper>{expected_reference}<tpEnteGov>{level}</tpEnteGov><indDest>0</indDest>"
        );
        assert!(xml.contains(&group), "{group}\n{xml}");
    }
}

/// Each value the city needs is refused when missing, never replaced by a guess.
#[tokio::test]
async fn a_lot_is_never_built_with_a_missing_or_unsupported_value() {
    let (_, cert) = test_certificate().await;
    let cases: [(&str, Change); 17] = [
        ("client", |p| p.taker = None),
        ("address", |p| p.taker.as_mut().expect("taker").address = None),
        ("personal use", |p| p.taker.as_mut().expect("taker").personal_use = None),
        ("service code", |p| p.municipal_service_code = None),
        ("NBS", |p| p.nbs_code = None),
        ("IBS/CBS", |p| p.ibscbs = None),
        ("a split of the fee", |p| p.national.split = None),
        ("ISS rate, as in a fixed ISS", |p| {
            p.national.split = Some(split_of(None, None));
        }),
        ("taxation", |p| p.municipal_tax.rps_taxation = Some("I".to_owned())),
        ("PIS, COFINS and CSLL in one amount", |p| p.csrf_cents = 4_650),
        ("public body answer", |p| set_level(p, None)),
        ("kind of purchase", |p| set_level(p, Some("4"))),
        ("a fixed ISS beside withheld ISS", |p| {
            p.national.split = Some(split_of(None, None));
            p.municipal_tax.fixed_iss_form = Some(FixedIssForm::Zero);
        }),
        ("another month", |p| p.competence_date = "2027-02-01".to_owned()),
        ("day of the service", |p| p.service_date = None),
        ("a day in another month", |p| {
            p.service_date = Some("2027-02-28".to_owned())
        }),
        ("a day in the future", |p| {
            p.service_date = Some("2027-03-06".to_owned())
        }),
    ];
    let provider = SaoPauloNfseProvider::new();
    for (what, change) in cases {
        let mut payload = emission_payload(NfseEnvironment::Producao);
        change(&mut payload);
        let id = provider.deterministic_document_id(&payload).expect("document id");
        let built = provider.build_and_sign_emission(&payload, &id, &cert);
        assert!(matches!(built, Err(NfseTransportError::Config(_))), "{what}");
    }
}

fn elements<'a, 'i>(node: roxmltree::Node<'a, 'i>) -> impl Iterator<Item = roxmltree::Node<'a, 'i>> {
    node.children().filter(roxmltree::Node::is_element)
}

fn child<'a, 'i>(node: roxmltree::Node<'a, 'i>, name: &str) -> roxmltree::Node<'a, 'i> {
    elements(node)
        .find(|node| node.tag_name().name() == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

/// The city's schemas are not in the repository. `scripts/nfse-sao-paulo-schemas.py` downloads them, and
/// this check runs only when `SP_NFSE_SCHEMAS_DIR` names their folder. CI downloads them when the city's site answers.
fn assert_city_schema(file: &str, xml: &str) {
    if let Ok(dir) = std::env::var("SP_NFSE_SCHEMAS_DIR") {
        assert_valid_xsd(&format!("{dir}/{file}"), xml);
    }
}

const RSA_SHA1_VERIFY_PY: &str = r#"
import base64, re, subprocess, sys, tempfile
message = sys.stdin.read()
signature, text = sys.argv[1], sys.argv[2]
certificate = re.search(r"<X509Certificate>([^<]+)</X509Certificate>", message).group(1)
with tempfile.TemporaryDirectory() as folder:
    def write(name, data):
        path = f"{folder}/{name}"
        with open(path, "wb") as file:
            file.write(data)
        return path
    cert = write("cert.der", base64.b64decode(certificate))
    key = subprocess.check_output(["openssl", "x509", "-inform", "DER", "-pubkey", "-noout", "-in", cert])
    subprocess.check_call([
        "openssl", "dgst", "-sha1", "-verify", write("key.pem", key),
        "-signature", write("sig.bin", base64.b64decode(signature)), write("text.txt", text.encode("ascii")),
    ], stdout=subprocess.DEVNULL)
"#;

/// OpenSSL checks an RPS or cancellation signature with the certificate inside the message.
fn verify_rsa_sha1(message: &str, signature: &str, text: &str) {
    let mut child = Command::new("python3")
        .args(["-c", RSA_SHA1_VERIFY_PY, signature, text])
        .stdin(Stdio::piped())
        .spawn()
        .expect("spawn python3");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(message.as_bytes())
        .expect("write message");
    let status = child.wait().expect("wait");
    assert!(status.success(), "the signature does not match {text:?}");
}
