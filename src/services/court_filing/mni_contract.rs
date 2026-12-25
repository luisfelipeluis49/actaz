//! CNJ MNI 2.2.2 outgoing SOAP request contract validator (#457, ADR 0079).
//!
//! Validates every envelope produced by `mni_schema::build_entregar_manifestacao_soap` against the
//! structural rules of CNJ MNI 2.2.2 (`servico-intercomunicacao-2.2.2.wsdl`,
//! `tipos-servico-intercomunicacao-2.2.2.xsd`, `intercomunicacao-2.2.2.xsd`, and the official CNJ
//! specification PDF `interoperabilidade_2.2.2.pdf`, accessed 2026-12-25).
//!
//! Because CNJ's `.xsd` files carry no explicit open-source redistribution licence, ActaZ does not
//! commit third-party XSD files into this public repository; instead, this first-party validator
//! runs in CI (`cargo test`) to enforce element order, namespaces, attribute names, and payload
//! encodings on generated requests. The fixture in `tests/fixtures/mni` is the exact request the builder
//! produces, and `scripts/mni-xsd-check.py` validates that fixture against the official files by hand.

use std::collections::HashSet;

use base64::Engine;
use roxmltree::{Document, Node};

use crate::services::court_filing::mni_schema::{
    MNI_HASH_ALGORITHM, NS_INTER, NS_SERVICE, NS_SOAP, NS_TYPES, parse_mni_datetime,
};

const ALLOWED_DOC_ATTRS: &[&str] = &[
    "idDocumento",
    "idDocumentoVinculado",
    "tipoDocumento",
    "mimetype",
    "nivelSigilo",
    "hash",
    "descricao",
    "tipoDocumentoLocal",
];

const ALLOWED_SIG_ATTRS: &[&str] = &[
    "assinatura",
    "dataAssinatura",
    "cadeiaCertificado",
    "algoritmoHash",
    "codificacaoCertificado",
];

/// Validates a serialized MNI 2.2.2 `entregarManifestacaoProcessual` SOAP 1.1 request envelope.
pub fn validate_mni_222_request(xml: &str) -> Result<(), String> {
    let doc = Document::parse(xml).map_err(|e| format!("invalid XML: {e}"))?;
    let root = doc.root_element();
    require_tag(root, NS_SOAP, "Envelope")?;
    let body = extract_soap_body(root)?;
    let op = extract_single_operation(body)?;
    validate_operation_children(op)
}

fn require_tag(node: Node<'_, '_>, expected_ns: &str, expected_name: &str) -> Result<(), String> {
    if node.tag_name().namespace() != Some(expected_ns) || node.tag_name().name() != expected_name {
        return Err(format!(
            "expected {{{expected_ns}}}{expected_name}, got {{{}}}{}",
            node.tag_name().namespace().unwrap_or(""),
            node.tag_name().name()
        ));
    }
    Ok(())
}

fn extract_soap_body<'a>(envelope: Node<'a, 'a>) -> Result<Node<'a, 'a>, String> {
    let elements: Vec<Node<'a, 'a>> = envelope.children().filter(|n| n.is_element()).collect();
    let body = match elements.as_slice() {
        [only] => *only,
        [first, second] => {
            require_tag(*first, NS_SOAP, "Header")?;
            *second
        }
        _ => return Err("SOAP Envelope must have optional Header and exactly one Body".to_string()),
    };
    require_tag(body, NS_SOAP, "Body")?;
    Ok(body)
}

fn extract_single_operation<'a>(body: Node<'a, 'a>) -> Result<Node<'a, 'a>, String> {
    let ops: Vec<Node<'a, 'a>> = body.children().filter(|n| n.is_element()).collect();
    let [op] = ops.as_slice() else {
        return Err("SOAP Body must contain exactly one operation element".to_string());
    };
    require_tag(*op, NS_SERVICE, "entregarManifestacaoProcessual")?;
    Ok(*op)
}

#[derive(Default)]
struct SequenceState {
    stage: u8,
    seen_numero_processo: bool,
    seen_data_envio: bool,
    doc_ids: HashSet<String>,
}

fn validate_operation_children(op: Node<'_, '_>) -> Result<(), String> {
    let mut state = SequenceState::default();
    for child in op.children().filter(|n| n.is_element()) {
        if child.tag_name().namespace() != Some(NS_TYPES) {
            return Err(format!(
                "child {} must use namespace {NS_TYPES}",
                child.tag_name().name()
            ));
        }
        validate_sequence_element(child, &mut state)?;
    }
    if !state.seen_numero_processo {
        return Err("missing required tip:numeroProcesso".to_string());
    }
    if state.doc_ids.is_empty() {
        return Err("at least one tip:documento is required".to_string());
    }
    if !state.seen_data_envio {
        return Err("missing required tip:dataEnvio".to_string());
    }
    Ok(())
}

fn validate_sequence_element(child: Node<'_, '_>, state: &mut SequenceState) -> Result<(), String> {
    match child.tag_name().name() {
        "idManifestante" => advance_once(&mut state.stage, 1, "idManifestante"),
        "senhaManifestante" => advance_once(&mut state.stage, 2, "senhaManifestante"),
        "numeroProcesso" => {
            advance_once(&mut state.stage, 3, "numeroProcesso")?;
            validate_cnj_text(child)?;
            state.seen_numero_processo = true;
            Ok(())
        }
        "documento" => {
            advance_repeatable(&mut state.stage, 4, "documento")?;
            validate_documento(child, &mut state.doc_ids)
        }
        "dataEnvio" => {
            advance_once(&mut state.stage, 5, "dataEnvio")?;
            validate_mni_datetime_node(child, "dataEnvio")?;
            state.seen_data_envio = true;
            Ok(())
        }
        "parametros" => advance_repeatable(&mut state.stage, 6, "parametros"),
        other => Err(format!(
            "unexpected element tip:{other} in entregarManifestacaoProcessual"
        )),
    }
}

fn advance_once(stage: &mut u8, target: u8, name: &str) -> Result<(), String> {
    if *stage >= target {
        return Err(format!("element tip:{name} is out of XSD order or repeated"));
    }
    *stage = target;
    Ok(())
}

fn advance_repeatable(stage: &mut u8, target: u8, name: &str) -> Result<(), String> {
    if *stage > target {
        return Err(format!("element tip:{name} is out of XSD order"));
    }
    *stage = target;
    Ok(())
}

fn validate_cnj_text(node: Node<'_, '_>) -> Result<(), String> {
    let text = node.text().unwrap_or("").trim();
    if text.len() != 20 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("numeroProcesso must be 20 ASCII digits, got '{text}'"));
    }
    Ok(())
}

fn validate_mni_datetime_node(node: Node<'_, '_>, label: &str) -> Result<(), String> {
    let text = node.text().unwrap_or("").trim();
    if parse_mni_datetime(text).is_none() {
        return Err(format!("{label} must be valid AAAAMMDDHHMMSS, got '{text}'"));
    }
    Ok(())
}

fn validate_documento(node: Node<'_, '_>, doc_ids: &mut HashSet<String>) -> Result<(), String> {
    check_allowed_attrs(node, ALLOWED_DOC_ATTRS, "documento")?;
    let id = require_non_empty_attr(node, "idDocumento")?;
    if !doc_ids.insert(id.to_string()) {
        return Err(format!("duplicate idDocumento '{id}'"));
    }
    if let Some(linked) = node.attribute("idDocumentoVinculado")
        && !doc_ids.contains(linked)
    {
        return Err(format!(
            "idDocumentoVinculado '{linked}' must reference an earlier document"
        ));
    }
    validate_documento_attrs(node)?;
    validate_documento_children(node)
}

fn validate_documento_attrs(node: Node<'_, '_>) -> Result<(), String> {
    let tipo = require_non_empty_attr(node, "tipoDocumento")?;
    if !tipo.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("tipoDocumento must be numeric TPU code, got '{tipo}'"));
    }
    let _mime = require_non_empty_attr(node, "mimetype")?;
    let sigilo = require_non_empty_attr(node, "nivelSigilo")?;
    if !matches!(sigilo, "0" | "1" | "2" | "3" | "4" | "5") {
        return Err(format!("nivelSigilo must be in 0..=5, got '{sigilo}'"));
    }
    let hash = require_non_empty_attr(node, "hash")?;
    let is_sha256 = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase());
    if !is_sha256 {
        return Err(format!(
            "hash must be 64 lowercase hex chars, got length {}",
            hash.len()
        ));
    }
    let _desc = require_non_empty_attr(node, "descricao")?;
    Ok(())
}

fn validate_documento_children(node: Node<'_, '_>) -> Result<(), String> {
    let mut stage: u8 = 0;
    let mut seen_conteudo = false;
    for child in node.children().filter(|n| n.is_element()) {
        if child.tag_name().namespace() != Some(NS_INTER) {
            return Err(format!(
                "documento child {} must use {NS_INTER}",
                child.tag_name().name()
            ));
        }
        match child.tag_name().name() {
            "conteudo" => {
                advance_once(&mut stage, 1, "conteudo")?;
                validate_base64(child.text().unwrap_or(""), "inter:conteudo")?;
                seen_conteudo = true;
            }
            "assinatura" => {
                advance_repeatable(&mut stage, 2, "assinatura")?;
                validate_assinatura(child)?;
            }
            other => return Err(format!("unexpected element inter:{other} inside documento")),
        }
    }
    if !seen_conteudo {
        return Err("documento missing required inter:conteudo".to_string());
    }
    Ok(())
}

fn validate_assinatura(node: Node<'_, '_>) -> Result<(), String> {
    check_allowed_attrs(node, ALLOWED_SIG_ATTRS, "assinatura")?;
    validate_base64(require_non_empty_attr(node, "assinatura")?, "assinatura")?;
    let data = require_non_empty_attr(node, "dataAssinatura")?;
    if parse_mni_datetime(data).is_none() {
        return Err(format!("dataAssinatura must be valid AAAAMMDDHHMMSS, got '{data}'"));
    }
    let chain = require_non_empty_attr(node, "cadeiaCertificado")?;
    let cod = require_non_empty_attr(node, "codificacaoCertificado")?;
    if !matches!(cod, "PEM" | "PkiPath") {
        return Err(format!("codificacaoCertificado must be PEM or PkiPath, got '{cod}'"));
    }
    if cod == "PEM"
        && (!chain.contains("-----BEGIN CERTIFICATE-----\n") || !chain.contains("-----END CERTIFICATE-----"))
    {
        return Err("PEM cadeiaCertificado must preserve line breaks and PEM boundaries".to_string());
    }
    let algorithm = require_non_empty_attr(node, "algoritmoHash")?;
    if algorithm != MNI_HASH_ALGORITHM {
        return Err(format!("algoritmoHash must be {MNI_HASH_ALGORITHM}, got '{algorithm}'"));
    }
    Ok(())
}

fn check_allowed_attrs(node: Node<'_, '_>, allowed: &[&str], tag: &str) -> Result<(), String> {
    for attr in node.attributes() {
        if !allowed.contains(&attr.name()) {
            return Err(format!("unexpected attribute '{}' on {tag}", attr.name()));
        }
    }
    Ok(())
}

fn require_non_empty_attr<'a>(node: Node<'a, 'a>, name: &str) -> Result<&'a str, String> {
    match node.attribute(name).map(str::trim) {
        Some(v) if !v.is_empty() => Ok(v),
        _ => Err(format!("missing or empty required attribute '{name}'")),
    }
}

fn validate_base64(raw: &str, label: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} base64 payload must not be empty"));
    }
    base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .map_err(|e| format!("{label} is not valid standard base64: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::court_filing::credentials::SecretBytes;
    use crate::services::court_filing::mni_cert::DetachedDocumentSignature;
    use crate::services::court_filing::mni_schema::{
        MniDocumentPayload, MniManifestacaoRequest, build_entregar_manifestacao_soap, tpu_document_code,
    };

    fn signed_doc(id: &str, linked: Option<&str>, sigilo: u8, role: &str) -> MniDocumentPayload {
        MniDocumentPayload {
            id_documento: id.to_string(),
            id_documento_vinculado: linked.map(str::to_string),
            tipo_documento: tpu_document_code(role),
            mimetype: "application/pdf".to_string(),
            nivel_sigilo: sigilo,
            hash_sha256: "a".repeat(64),
            descricao: "Petição intermediária — ação nº 1º & prova".to_string(),
            bytes: SecretBytes::new(b"%PDF-1.4\n%%EOF\n".to_vec()),
            signature: Some(DetachedDocumentSignature {
                signature_b64: "U0lHTkFUVVJF".to_string(),
                signed_at_mni: "20261223120000".to_string(),
                cert_chain_pem: "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n".to_string(),
            }),
        }
    }

    #[test]
    fn generated_mni_222_multi_document_envelope_satisfies_official_contract() {
        let docs = vec![
            signed_doc("1", None, 0, "petition"),
            signed_doc("2", Some("1"), 1, "evidence"),
        ];
        let soap = build_entregar_manifestacao_soap(&MniManifestacaoRequest {
            id_manifestante: Some("12345678909"),
            senha_manifestante: None,
            numero_processo: "00012343220235020001",
            data_envio: "20261223120000",
            documents: &docs,
        });
        validate_mni_222_request(soap.as_str().expect("utf8")).expect("valid MNI 2.2.2 request");
    }

    #[test]
    fn contract_rejects_wrong_element_order_bad_hash_and_flattened_pem() {
        let docs = vec![signed_doc("1", None, 0, "petition")];
        let valid = build_entregar_manifestacao_soap(&MniManifestacaoRequest {
            id_manifestante: None,
            senha_manifestante: None,
            numero_processo: "00012343220235020001",
            data_envio: "20261223120000",
            documents: &docs,
        });
        let xml = valid.as_str().unwrap();

        let (date, number) = (
            "<tip:dataEnvio>20261223120000</tip:dataEnvio>",
            "<tip:numeroProcesso>00012343220235020001</tip:numeroProcesso>",
        );
        let without_date = xml.replace(date, "");
        assert!(validate_mni_222_request(&without_date).is_err());

        let swapped_order = without_date.replace(number, &format!("{date}{number}"));
        assert_eq!(swapped_order.len(), xml.len(), "only the order may change");
        let err = validate_mni_222_request(&swapped_order).expect_err("wrong order");
        assert!(err.contains("out of XSD order"), "refused for another reason: {err}");

        let bad_hash = xml.replace(&"a".repeat(64), "NOT-A-SHA256");
        assert!(validate_mni_222_request(&bad_hash).is_err());

        let flat_pem = xml.replace("&#10;", " ");
        assert!(validate_mni_222_request(&flat_pem).is_err());
    }

    /// The file that `scripts/mni-xsd-check.py` validates against the official schema of the CNJ. When the
    /// request changes on purpose, run the test with `MNI_WRITE_FIXTURE=1` and then run the script again.
    #[test]
    fn the_fixture_checked_against_the_official_schema_is_our_request() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/mni/entregar-manifestacao-2.2.2.xml"
        );
        let docs = ["petition", "procuracao", "guia", "evidence", "other"]
            .iter()
            .enumerate()
            .map(|(i, role)| signed_doc(&(i + 1).to_string(), (i > 0).then_some("1"), u8::from(i == 1), role))
            .collect::<Vec<_>>();
        let soap = build_entregar_manifestacao_soap(&MniManifestacaoRequest {
            id_manifestante: Some("12345678909"),
            senha_manifestante: None,
            numero_processo: "00012343220235020001",
            data_envio: "20261223120000",
            documents: &docs,
        });
        let request = soap.as_str().expect("utf8");
        if std::env::var_os("MNI_WRITE_FIXTURE").is_some() {
            std::fs::write(path, format!("{request}\n")).expect("write the fixture");
        }
        validate_mni_222_request(request).expect("valid MNI 2.2.2 request");
        let fixture = std::fs::read_to_string(path).expect("fixture");
        assert_eq!(fixture.trim_end(), request);
    }

    #[test]
    fn contract_rejects_unknown_attribute_and_dangling_linked_document() {
        let docs = vec![signed_doc("1", Some("99"), 0, "evidence")];
        let dangling = build_entregar_manifestacao_soap(&MniManifestacaoRequest {
            id_manifestante: None,
            senha_manifestante: None,
            numero_processo: "00012343220235020001",
            data_envio: "20261223120000",
            documents: &docs,
        });
        assert!(validate_mni_222_request(dangling.as_str().unwrap()).is_err());

        let ok_docs = vec![signed_doc("1", None, 0, "petition")];
        let ok = build_entregar_manifestacao_soap(&MniManifestacaoRequest {
            id_manifestante: None,
            senha_manifestante: None,
            numero_processo: "00012343220235020001",
            data_envio: "20261223120000",
            documents: &ok_docs,
        });
        let bad_attr = ok
            .as_str()
            .unwrap()
            .replace("nivelSigilo=\"0\"", "nivelSigilo=\"0\" foo=\"bar\"");
        assert!(validate_mni_222_request(&bad_attr).is_err());
    }
}
