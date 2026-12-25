//! Strict + protocol-preserving CNJ MNI 2.2.2 reply parser (#436, #457, ADR 0079).
//!
//! Guarantees:
//! - Reads SOAP 1.1 XML directly or inside MTOM `multipart/related` (`application/xop+xml` + `xop:Include`).
//! - Decodes UTF-8, ISO-8859-1, Windows-1252, and UTF-16 replies; decodes named & numeric entities via `roxmltree`.
//! - Refuses unbalanced XML, DTDs, excessive nesting depth (> 64), repeated single fields,
//!   XML comments masquerading as field text, element children inside text fields, and foreign namespaces.
//! - Rejects placeholder protocols with no non-zero digit (`"0"`, `"0000"`, `"---"`).
//! - **Confirmed vs. Unconfirmed protocols:** only a clean `sucesso=true` SOAP reply produces a
//!   confirmed protocol (`protocol_unconfirmed = false`); every non-success, fault, malformed,
//!   cut-body, or lenient-salvage reply stores any readable non-zero protocol as UNCONFIRMED
//!   (`protocol_unconfirmed = true`) and preserves a second distinct protocol if two appear.

use std::collections::HashMap;

use base64::Engine;
use roxmltree::{Document, Node, ParsingOptions};

use crate::models::filing_proof::{MAX_PROOF_KILOBYTES, PROOF_MIME_TYPES};
use crate::services::court_filing::mni_mtom::{normalize_cid, unpack_http_reply};
use crate::services::court_filing::mni_salvage::{
    MAX_XML_DEPTH, normalize_protocol_candidate, salvage_unconfirmed_from_xml, unconfirmed_handoff_or,
};
use crate::services::court_filing::mni_schema::{NS_INTER, NS_SERVICE, NS_SOAP, NS_TYPES, parse_mni_datetime};
use crate::services::court_filing::mni_send::{MniResponse, MniTransportError};
use crate::services::vault;

pub use crate::services::court_filing::mni_salvage::{
    MAX_COURT_MESSAGE_CHARS, is_plausible_protocol, salvage_from_http_bytes_or, sanitize_court_message,
    unescape_xml_entities,
};

pub const NS_XOP: &str = "http://www.w3.org/2004/08/xop/include";
const MAX_RECEIPT_BYTES: usize = MAX_PROOF_KILOBYTES as usize * 1024;
const MAX_XML_NODES: u32 = 50_000;

/// Parses a plain SOAP XML reply (UTF-8, ISO-8859-1, Windows-1252, or UTF-16).
pub fn parse_entregar_manifestacao_reply(body: &[u8]) -> Result<MniResponse, MniTransportError> {
    parse_entregar_manifestacao_http_reply(None, body)
}

/// Parses an HTTP reply body, supporting MTOM `multipart/related`, multiple encodings, and plain SOAP XML.
/// On any unpack/decode/XML failure, salvages readable non-zero protocols from raw bytes as UNCONFIRMED.
pub fn parse_entregar_manifestacao_http_reply(
    content_type: Option<&str>,
    body: &[u8],
) -> Result<MniResponse, MniTransportError> {
    let (xml_text, attachments) = match unpack_http_reply(content_type, body) {
        Ok(pair) => pair,
        Err(err) => {
            return Err(salvage_from_http_bytes_or(
                content_type,
                body,
                "unreadable_court_reply",
                err,
            ));
        }
    };
    let opts = ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_XML_NODES,
        ..ParsingOptions::default()
    };
    let doc = match Document::parse_with_options(&xml_text, opts) {
        Ok(doc) => doc,
        Err(_) => {
            if let Some(handoff) = salvage_unconfirmed_from_xml(&xml_text, "unreadable_court_reply") {
                return Err(handoff);
            }
            if !looks_like_soap_envelope(&xml_text) && looks_like_captcha_or_html(&xml_text) {
                return Err(MniTransportError::CaptchaOrBlock);
            }
            return Err(MniTransportError::UnreadableReply);
        }
    };
    validate_document_reply(&doc, &xml_text, &attachments)
}

fn looks_like_soap_envelope(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("schemas.xmlsoap.org/soap/envelope") || lower.contains(":envelope") || lower.contains("<envelope")
}

fn looks_like_captcha_or_html(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("g-recaptcha")
        || lower.contains("h-captcha")
        || lower.contains("cf-turnstile")
        || lower.contains("<!doctype html")
        || lower.contains("<html")
}

#[derive(Default)]
struct ExtractedReply {
    has_fault: bool,
    has_response: bool,
    structural_error: bool,
    is_soap_envelope: bool,
    sucesso: Option<String>,
    mensagem: Option<String>,
    protocolo: Option<String>,
    secondary_protocolo: Option<String>,
    data_operacao: Option<String>,
    recibo_inline: Option<String>,
    recibo_cid: Option<String>,
}

fn validate_document_reply(
    doc: &Document<'_>,
    raw_xml: &str,
    attachments: &HashMap<String, Vec<u8>>,
) -> Result<MniResponse, MniTransportError> {
    if max_element_depth(doc.root_element()) > MAX_XML_DEPTH {
        return Err(salvage_unconfirmed_from_xml(raw_xml, "unreadable_court_reply")
            .unwrap_or(MniTransportError::UnreadableReply));
    }
    let extracted = extract_soap_reply(doc);
    let has_plausible_proto = normalize_protocol_candidate(extracted.protocolo.as_deref()).is_some();
    if !extracted.is_soap_envelope && !has_plausible_proto && looks_like_captcha_or_html(raw_xml) {
        return Err(MniTransportError::CaptchaOrBlock);
    }
    finalize_extracted_reply(extracted, raw_xml, attachments)
}

fn max_element_depth(root: Node<'_, '_>) -> usize {
    let mut stack = vec![(root, 1usize)];
    let mut deepest = 0usize;
    while let Some((node, depth)) = stack.pop() {
        deepest = deepest.max(depth);
        if deepest > MAX_XML_DEPTH {
            return deepest;
        }
        for child in node.children().filter(|n| n.is_element()) {
            stack.push((child, depth + 1));
        }
    }
    deepest
}

fn extract_soap_reply(doc: &Document<'_>) -> ExtractedReply {
    let mut out = ExtractedReply::default();
    let root = doc.root_element();
    if !is_soap_element(root, "Envelope") {
        out.structural_error = true;
        scan_response_anywhere(root, &mut out);
        return out;
    }
    out.is_soap_envelope = true;
    let Some(body) = find_unique_soap_body(root, &mut out) else {
        out.structural_error = true;
        scan_response_anywhere(root, &mut out);
        return out;
    };
    inspect_soap_body(body, &mut out);
    out
}

fn find_unique_soap_body<'a, 'd>(envelope: Node<'a, 'd>, out: &mut ExtractedReply) -> Option<Node<'a, 'd>> {
    let mut body = None;
    for child in envelope.children().filter(|n| n.is_element()) {
        if is_soap_element(child, "Header") {
            continue;
        }
        if is_soap_element(child, "Body") {
            if body.replace(child).is_some() {
                out.structural_error = true;
            }
            continue;
        }
        out.structural_error = true;
    }
    body
}

fn inspect_soap_body(body: Node<'_, '_>, out: &mut ExtractedReply) {
    for child in body.children().filter(|n| n.is_element()) {
        if is_soap_element(child, "Fault") {
            out.has_fault = true;
            continue;
        }
        if is_mni_response_element(child) {
            if out.has_response {
                out.structural_error = true;
            }
            out.has_response = true;
            extract_response_fields(child, out);
            continue;
        }
        out.structural_error = true;
    }
}

fn scan_response_anywhere(root: Node<'_, '_>, out: &mut ExtractedReply) {
    for node in root.descendants().filter(|n| n.is_element()) {
        if is_mni_response_element(node) {
            extract_response_fields(node, out);
            break;
        }
    }
}

fn extract_response_fields(resp: Node<'_, '_>, out: &mut ExtractedReply) {
    for child in resp.children().filter(|n| n.is_element()) {
        if !is_allowed_mni_field_ns(child.tag_name().namespace()) {
            out.structural_error = true;
            continue;
        }
        match child.tag_name().name() {
            "sucesso" => assign_single(
                &mut out.sucesso,
                collect_strict_text(child, &mut out.structural_error),
                &mut out.structural_error,
            ),
            "mensagem" => assign_single(
                &mut out.mensagem,
                collect_strict_text(child, &mut out.structural_error),
                &mut out.structural_error,
            ),
            "protocoloRecebimento" => record_protocol_field(child, out),
            "dataOperacao" => assign_single(
                &mut out.data_operacao,
                collect_strict_text(child, &mut out.structural_error),
                &mut out.structural_error,
            ),
            "recibo" => extract_recibo_field(child, out),
            _ => {}
        }
    }
}

fn record_protocol_field(node: Node<'_, '_>, out: &mut ExtractedReply) {
    let mut field_malformed = false;
    let val = collect_strict_text(node, &mut field_malformed);
    if field_malformed {
        out.structural_error = true;
        return;
    }
    if out.protocolo.is_none() {
        out.protocolo = Some(val);
        return;
    }
    out.structural_error = true;
    let first_norm = normalize_protocol_candidate(out.protocolo.as_deref());
    let second_norm = normalize_protocol_candidate(Some(&val));
    let Some(second) = second_norm else {
        return;
    };
    if first_norm.is_none() {
        out.protocolo = Some(second);
    } else if first_norm.as_deref() != Some(second.as_str()) && out.secondary_protocolo.is_none() {
        out.secondary_protocolo = Some(second);
    }
}

fn assign_single(slot: &mut Option<String>, value: String, structural_error: &mut bool) {
    if slot.is_some() {
        *structural_error = true;
    } else {
        *slot = Some(value);
    }
}

fn extract_recibo_field(node: Node<'_, '_>, out: &mut ExtractedReply) {
    if out.recibo_inline.is_some() || out.recibo_cid.is_some() {
        out.structural_error = true;
        return;
    }
    let elem_children: Vec<Node<'_, '_>> = node.children().filter(|n| n.is_element()).collect();
    if elem_children.is_empty() {
        out.recibo_inline = Some(collect_strict_text(node, &mut out.structural_error));
        return;
    }
    if elem_children.len() != 1 {
        out.structural_error = true;
        return;
    }
    let inc = elem_children[0];
    if inc.tag_name().namespace() == Some(NS_XOP)
        && inc.tag_name().name() == "Include"
        && let Some(href) = inc.attribute("href")
        && let Some(cid) = href.trim().strip_prefix("cid:")
    {
        out.recibo_cid = Some(normalize_cid(cid));
        return;
    }
    out.structural_error = true;
}

/// Collects ONLY text/CDATA children and flags any XML comment or element child as malformed (#457)
/// so `12<!--x-->34`, `<!--x-->true`, and `<!--true-->` are all rejected as malformed XML.
fn collect_strict_text(node: Node<'_, '_>, structural_error: &mut bool) -> String {
    let mut out = String::new();
    for child in node.children() {
        if child.is_text() {
            if let Some(t) = child.text() {
                out.push_str(t);
            }
        } else if child.is_element() || child.is_comment() {
            *structural_error = true;
        }
    }
    out
}

fn finalize_extracted_reply(
    extracted: ExtractedReply,
    raw_xml: &str,
    attachments: &HashMap<String, Vec<u8>>,
) -> Result<MniResponse, MniTransportError> {
    let protocol = normalize_protocol_candidate(extracted.protocolo.as_deref());
    let secondary = extracted.secondary_protocolo.clone();
    check_reply_status(&extracted, raw_xml, protocol.as_deref(), secondary.as_deref())?;
    let protocol_number = protocol.ok_or(MniTransportError::MissingProtocolNumber)?;
    let Some(filed_at) = extracted.data_operacao.as_deref().and_then(parse_mni_datetime) else {
        return Err(MniTransportError::HandoffWithProtocol {
            code: "invalid_court_timestamp",
            protocol_number,
            protocol_unconfirmed: false,
            secondary_protocol: None,
            court_message: None,
            filed_at: None,
        });
    };
    let Ok(receipt_pdf) = resolve_receipt_bytes(&extracted, attachments) else {
        return Err(MniTransportError::HandoffWithProtocol {
            code: "missing_court_receipt",
            protocol_number,
            protocol_unconfirmed: false,
            secondary_protocol: None,
            court_message: None,
            filed_at: Some(filed_at),
        });
    };
    Ok(MniResponse {
        external_reference: Some(protocol_number.clone()),
        protocol_number,
        filed_at,
        receipt_pdf,
        evidence_screenshots: Vec::new(),
    })
}

fn check_reply_status(
    extracted: &ExtractedReply,
    raw_xml: &str,
    protocol: Option<&str>,
    secondary: Option<&str>,
) -> Result<(), MniTransportError> {
    let court_msg = sanitize_court_message(extracted.mensagem.as_deref());
    if extracted.has_fault {
        let fallback = fault_with_optional_message("mni_soap_fault", court_msg.clone());
        return Err(handoff_with_salvage_fallback(
            protocol,
            secondary,
            raw_xml,
            "mni_soap_fault",
            court_msg,
            fallback,
        ));
    }
    if !extracted.has_response || extracted.structural_error {
        return Err(handoff_with_salvage_fallback(
            protocol,
            secondary,
            raw_xml,
            "unreadable_court_reply",
            court_msg,
            MniTransportError::UnreadableReply,
        ));
    }
    check_sucesso_field(extracted.sucesso.as_deref(), raw_xml, protocol, secondary, court_msg)
}

fn check_sucesso_field(
    sucesso: Option<&str>,
    raw_xml: &str,
    protocol: Option<&str>,
    secondary: Option<&str>,
    court_msg: Option<String>,
) -> Result<(), MniTransportError> {
    let code = match sucesso.map(str::trim) {
        Some("true" | "1" | "TRUE") => return Ok(()),
        Some("false" | "0" | "FALSE") => "mni_rejected_by_court",
        _ => "unrecognized_court_status",
    };
    let fallback = fault_with_optional_message(code, court_msg.clone());
    Err(handoff_with_salvage_fallback(
        protocol, secondary, raw_xml, code, court_msg, fallback,
    ))
}

fn handoff_with_salvage_fallback(
    protocol: Option<&str>,
    secondary: Option<&str>,
    raw_xml: &str,
    code: &'static str,
    court_msg: Option<String>,
    fallback: MniTransportError,
) -> MniTransportError {
    if protocol.is_some() {
        return unconfirmed_handoff_or(
            protocol.map(str::to_string),
            secondary.map(str::to_string),
            code,
            court_msg,
            fallback,
        );
    }
    if let Some(MniTransportError::HandoffWithProtocol {
        protocol_number,
        secondary_protocol,
        ..
    }) = salvage_unconfirmed_from_xml(raw_xml, code)
    {
        return MniTransportError::HandoffWithProtocol {
            code,
            protocol_number,
            protocol_unconfirmed: true,
            secondary_protocol,
            court_message: court_msg,
            filed_at: None,
        };
    }
    fallback
}

fn fault_with_optional_message(code: &'static str, court_message: Option<String>) -> MniTransportError {
    match court_message {
        Some(msg) => MniTransportError::FaultWithMessage {
            code,
            court_message: msg,
        },
        None => MniTransportError::Fault(code),
    }
}

fn resolve_receipt_bytes(
    extracted: &ExtractedReply,
    attachments: &HashMap<String, Vec<u8>>,
) -> Result<Vec<u8>, MniTransportError> {
    let bytes = if let Some(ref cid) = extracted.recibo_cid {
        attachments
            .get(cid)
            .cloned()
            .ok_or(MniTransportError::UnreadableReply)?
    } else {
        let encoded = extracted
            .recibo_inline
            .as_deref()
            .ok_or(MniTransportError::UnreadableReply)?;
        let compact: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.is_empty() {
            return Err(MniTransportError::UnreadableReply);
        }
        base64::engine::general_purpose::STANDARD
            .decode(compact)
            .map_err(|_| MniTransportError::UnreadableReply)?
    };
    if bytes.is_empty() || bytes.len() > MAX_RECEIPT_BYTES {
        return Err(MniTransportError::UnreadableReply);
    }
    let valid_mime = vault::sniff_mime(&bytes).is_some_and(|m| PROOF_MIME_TYPES.contains(&m));
    if !valid_mime {
        return Err(MniTransportError::UnreadableReply);
    }
    Ok(bytes)
}

fn is_soap_element(node: Node<'_, '_>, local: &str) -> bool {
    node.tag_name().namespace() == Some(NS_SOAP) && node.tag_name().name() == local
}

fn is_mni_response_element(node: Node<'_, '_>) -> bool {
    node.tag_name().name() == "entregarManifestacaoProcessualResposta"
        && matches!(node.tag_name().namespace(), Some(NS_SERVICE) | Some(NS_TYPES))
}

fn is_allowed_mni_field_ns(ns: Option<&str>) -> bool {
    matches!(ns, Some(NS_TYPES) | Some(NS_SERVICE) | Some(NS_INTER) | None)
}
