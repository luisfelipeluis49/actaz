//! Strict + protocol-preserving CNJ MNI 2.2.2 reply parser (#436, #457, ADR 0079).
//!
//! Guarantees:
//! - Reads SOAP 1.1 XML directly or inside MTOM `multipart/related` (`application/xop+xml` + `xop:Include`).
//! - Decodes both UTF-8 and ISO-8859-1 replies (from `Content-Type` charset or XML declaration).
//! - Decodes named and numeric XML entities (`&#13;`, `&#xE7;`, etc.) via `roxmltree`.
//! - Refuses unbalanced XML, DTDs, excessive nesting depth (> 64), repeated single fields,
//!   and foreign namespaces.
//! - **Never loses a court protocol number:** if a readable `<protocoloRecebimento>` exists in
//!   the reply (even when `sucesso=false`, `recibo` is missing/corrupt, `dataOperacao` is invalid,
//!   another field is repeated/foreign, the document is truncated after the protocol, or HTTP
//!   returned 500), it returns `MniTransportError::HandoffWithProtocol` so the workflow saves it.

use std::collections::HashMap;

use base64::Engine;
use roxmltree::{Document, Node, ParsingOptions};
use xmlparser::{ElementEnd, Token, Tokenizer};

use crate::models::filing_proof::{MAX_PROOF_KILOBYTES, PROOF_MIME_TYPES};
use crate::services::court_filing::mni_mtom::{normalize_cid, unpack_http_reply};
use crate::services::court_filing::mni_schema::{
    NS_INTER, NS_SERVICE, NS_SOAP, NS_TYPES, parse_mni_datetime, strip_invalid_xml_chars,
};
use crate::services::court_filing::pje_mni::{MniResponse, MniTransportError};
use crate::services::vault;

pub const NS_XOP: &str = "http://www.w3.org/2004/08/xop/include";
const MAX_RECEIPT_BYTES: usize = MAX_PROOF_KILOBYTES as usize * 1024;
const MAX_XML_DEPTH: usize = 64;
const MAX_XML_NODES: u32 = 50_000;

/// Parses a plain SOAP XML reply (UTF-8 or ISO-8859-1 declared in XML prolog).
pub fn parse_entregar_manifestacao_reply(body: &[u8]) -> Result<MniResponse, MniTransportError> {
    parse_entregar_manifestacao_http_reply(None, body)
}

/// Parses an HTTP reply body, supporting MTOM `multipart/related`, ISO-8859-1, and plain SOAP XML.
pub fn parse_entregar_manifestacao_http_reply(
    content_type: Option<&str>,
    body: &[u8],
) -> Result<MniResponse, MniTransportError> {
    let (xml_text, attachments) = unpack_http_reply(content_type, body)?;
    if looks_like_captcha_or_html(&xml_text) {
        return Err(MniTransportError::CaptchaOrBlock);
    }
    let opts = ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_XML_NODES,
        ..ParsingOptions::default()
    };
    let doc = match Document::parse_with_options(&xml_text, opts) {
        Ok(doc) => doc,
        Err(_) => return Err(salvage_or_unreadable(&xml_text, "unreadable_court_reply")),
    };
    validate_document_reply(&doc, &xml_text, &attachments)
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
    sucesso: Option<String>,
    mensagem: Option<String>,
    protocolo: Option<String>,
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
        return Err(salvage_or_unreadable(raw_xml, "unreadable_court_reply"));
    }
    let extracted = extract_soap_reply(doc);
    finalize_extracted_reply(extracted, attachments)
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
            "sucesso" => assign_single(&mut out.sucesso, collect_text(child), &mut out.structural_error),
            "mensagem" => assign_single(&mut out.mensagem, collect_text(child), &mut out.structural_error),
            "protocoloRecebimento" => assign_single(&mut out.protocolo, collect_text(child), &mut out.structural_error),
            "dataOperacao" => assign_single(&mut out.data_operacao, collect_text(child), &mut out.structural_error),
            "recibo" => extract_recibo_field(child, out),
            _ => {}
        }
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
        out.recibo_inline = Some(collect_text(node));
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

fn collect_text(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for child in node.children() {
        if let Some(t) = child.text() {
            out.push_str(t);
        }
    }
    out
}

fn finalize_extracted_reply(
    extracted: ExtractedReply,
    attachments: &HashMap<String, Vec<u8>>,
) -> Result<MniResponse, MniTransportError> {
    let protocol = normalize_protocol_candidate(extracted.protocolo.as_deref());
    check_reply_status(&extracted, &protocol)?;
    let protocol_number = protocol.ok_or(MniTransportError::MissingProtocolNumber)?;
    let Some(filed_at) = extracted.data_operacao.as_deref().and_then(parse_mni_datetime) else {
        return Err(MniTransportError::HandoffWithProtocol {
            code: "invalid_court_timestamp",
            protocol_number,
        });
    };
    let Ok(receipt_pdf) = resolve_receipt_bytes(&extracted, attachments) else {
        return Err(MniTransportError::HandoffWithProtocol {
            code: "missing_court_receipt",
            protocol_number,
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

fn check_reply_status(extracted: &ExtractedReply, protocol: &Option<String>) -> Result<(), MniTransportError> {
    if extracted.has_fault {
        return Err(handoff_with_protocol_or(
            protocol.clone(),
            "mni_soap_fault",
            MniTransportError::Fault("mni_soap_fault"),
        ));
    }
    if !extracted.has_response || extracted.structural_error {
        return Err(handoff_with_protocol_or(
            protocol.clone(),
            "unreadable_court_reply",
            MniTransportError::UnreadableReply,
        ));
    }
    let ok = matches!(extracted.sucesso.as_deref().map(str::trim), Some("true" | "1" | "TRUE"));
    if !ok {
        return Err(handoff_with_protocol_or(
            protocol.clone(),
            "mni_rejected_by_court",
            MniTransportError::Fault("mni_rejected_by_court"),
        ));
    }
    Ok(())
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

fn handoff_with_protocol_or(
    protocol: Option<String>,
    code: &'static str,
    fallback: MniTransportError,
) -> MniTransportError {
    match protocol {
        Some(protocol_number) => MniTransportError::HandoffWithProtocol { code, protocol_number },
        None => fallback,
    }
}

fn normalize_protocol_candidate(raw: Option<&str>) -> Option<String> {
    let cleaned = strip_invalid_xml_chars(raw?.trim());
    let trimmed = cleaned.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 120 {
        return None;
    }
    Some(trimmed.to_string())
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

/// Best-effort protocol salvage for truncated/unbalanced XML so we NEVER lose a court protocol.
fn salvage_or_unreadable(xml: &str, code: &'static str) -> MniTransportError {
    match salvage_protocol_from_partial_xml(xml) {
        Some(protocol_number) => MniTransportError::HandoffWithProtocol { code, protocol_number },
        None => MniTransportError::UnreadableReply,
    }
}

fn salvage_protocol_from_partial_xml(xml: &str) -> Option<String> {
    let mut capturing = false;
    let mut buf = String::new();
    let mut depth = 0usize;
    for token in Tokenizer::from(xml) {
        let Ok(token) = token else {
            break;
        };
        if handle_salvage_token(token, &mut capturing, &mut buf, &mut depth) {
            return normalize_protocol_candidate(Some(&buf));
        }
    }
    None
}

fn handle_salvage_token(token: Token<'_>, capturing: &mut bool, buf: &mut String, depth: &mut usize) -> bool {
    match token {
        Token::ElementStart { local, .. } => {
            *depth += 1;
            if *depth <= MAX_XML_DEPTH && local.as_str() == "protocoloRecebimento" {
                *capturing = true;
                buf.clear();
            }
        }
        Token::ElementEnd {
            end: ElementEnd::Close(_, local),
            ..
        } => {
            *depth = depth.saturating_sub(1);
            if *capturing && local.as_str() == "protocoloRecebimento" {
                *capturing = false;
                return true;
            }
        }
        Token::ElementEnd {
            end: ElementEnd::Empty, ..
        } => {
            *depth = depth.saturating_sub(1);
            *capturing = false;
        }
        Token::Text { text } if *capturing => buf.push_str(&unescape_xml_entities(text.as_str())),
        Token::Cdata { text, .. } if *capturing => buf.push_str(text.as_str()),
        _ => {}
    }
    false
}

/// Unescapes standard named XML entities and decimal/hex numeric character references (`&#13;`, `&#xE7;`).
pub fn unescape_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp + 1..];
        let Some(semi) = rest.find(';') else {
            out.push('&');
            break;
        };
        let entity = &rest[..semi];
        if let Some(ch) = decode_entity(entity) {
            out.push(ch);
        } else {
            out.push('&');
            out.push_str(entity);
            out.push(';');
        }
        rest = &rest[semi + 1..];
    }
    out.push_str(rest);
    out
}

fn decode_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
            u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32)
        }
        _ if entity.starts_with('#') => entity[1..].parse::<u32>().ok().and_then(char::from_u32),
        _ => None,
    }
}
