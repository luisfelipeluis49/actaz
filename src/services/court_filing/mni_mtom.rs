//! MTOM (`multipart/related`) and charset (`UTF-8` / `ISO-8859-1`) unpacking for MNI 2.2.2 replies (#457).

use std::collections::HashMap;

use base64::Engine;

use crate::services::court_filing::pje_mni::MniTransportError;

struct MimePart {
    content_type: Option<String>,
    content_id: Option<String>,
    transfer_encoding: Option<String>,
    body: Vec<u8>,
}

/// Unpacks an HTTP reply body into `(soap_xml_utf8, cid_to_attachment_bytes)`.
/// Supports plain SOAP XML (`UTF-8` or `ISO-8859-1`) and MTOM `multipart/related` packages.
pub(super) fn unpack_http_reply(
    content_type: Option<&str>,
    body: &[u8],
) -> Result<(String, HashMap<String, Vec<u8>>), MniTransportError> {
    if let Some(ct) = content_type
        && is_multipart_related(ct)
    {
        return parse_mtom_multipart(ct, body);
    }
    let text = decode_xml_bytes(body, content_type)?;
    Ok((text, HashMap::new()))
}

pub(super) fn normalize_cid(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('<').trim_end_matches('>');
    percent_decode_ascii(trimmed)
}

fn is_multipart_related(content_type: &str) -> bool {
    content_type.to_ascii_lowercase().contains("multipart/related")
}

fn parse_mtom_multipart(
    content_type: &str,
    body: &[u8],
) -> Result<(String, HashMap<String, Vec<u8>>), MniTransportError> {
    let boundary = extract_header_param(content_type, "boundary").ok_or(MniTransportError::UnreadableReply)?;
    let start_cid = extract_header_param(content_type, "start").map(|s| normalize_cid(&s));
    let parts = split_mime_parts(body, &boundary)?;
    let root_idx = find_root_part_index(&parts, start_cid.as_deref()).ok_or(MniTransportError::UnreadableReply)?;
    let root_part = &parts[root_idx];
    let xml = decode_xml_bytes(&root_part.body, root_part.content_type.as_deref())?;
    let mut attachments = HashMap::new();
    for (idx, part) in parts.into_iter().enumerate() {
        if idx == root_idx {
            continue;
        }
        if let Some(cid) = part.content_id {
            let decoded = decode_part_transfer(part.body, part.transfer_encoding.as_deref())?;
            attachments.insert(normalize_cid(&cid), decoded);
        }
    }
    Ok((xml, attachments))
}

fn split_mime_parts(body: &[u8], boundary: &str) -> Result<Vec<MimePart>, MniTransportError> {
    let marker = format!("--{boundary}").into_bytes();
    let positions = find_boundary_positions(body, &marker);
    if positions.len() < 2 {
        return Err(MniTransportError::UnreadableReply);
    }
    let mut parts = Vec::new();
    for window in positions.windows(2) {
        let start = window[0] + marker.len();
        if body[start..].starts_with(b"--") {
            break;
        }
        let chunk = trim_trailing_crlf(trim_leading_crlf(&body[start..window[1]]));
        if let Some(part) = parse_single_mime_part(chunk) {
            parts.push(part);
        }
    }
    Ok(parts)
}

fn find_boundary_positions(body: &[u8], marker: &[u8]) -> Vec<usize> {
    let mut positions = Vec::new();
    let mut i = 0;
    while i + marker.len() <= body.len() {
        if &body[i..i + marker.len()] == marker {
            positions.push(i);
            i += marker.len();
        } else {
            i += 1;
        }
    }
    positions
}

fn parse_single_mime_part(chunk: &[u8]) -> Option<MimePart> {
    let (header_bytes, body_bytes) = split_headers_and_body(chunk)?;
    let header_str = std::str::from_utf8(header_bytes).ok()?;
    let mut content_type = None;
    let mut content_id = None;
    let mut transfer_encoding = None;
    for line in header_str.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let val = value.trim().to_string();
        match name.trim().to_ascii_lowercase().as_str() {
            "content-type" => content_type = Some(val),
            "content-id" => content_id = Some(val),
            "content-transfer-encoding" => transfer_encoding = Some(val),
            _ => {}
        }
    }
    Some(MimePart {
        content_type,
        content_id,
        transfer_encoding,
        body: body_bytes.to_vec(),
    })
}

fn split_headers_and_body(chunk: &[u8]) -> Option<(&[u8], &[u8])> {
    if let Some(pos) = find_subslice(chunk, b"\r\n\r\n") {
        return Some((&chunk[..pos], &chunk[pos + 4..]));
    }
    find_subslice(chunk, b"\n\n").map(|pos| (&chunk[..pos], &chunk[pos + 2..]))
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn trim_leading_crlf(bytes: &[u8]) -> &[u8] {
    bytes
        .strip_prefix(b"\r\n")
        .or_else(|| bytes.strip_prefix(b"\n"))
        .unwrap_or(bytes)
}

fn trim_trailing_crlf(bytes: &[u8]) -> &[u8] {
    bytes
        .strip_suffix(b"\r\n")
        .or_else(|| bytes.strip_suffix(b"\n"))
        .unwrap_or(bytes)
}

fn find_root_part_index(parts: &[MimePart], start_cid: Option<&str>) -> Option<usize> {
    if let Some(target) = start_cid
        && let Some(idx) = parts
            .iter()
            .position(|p| p.content_id.as_deref().map(normalize_cid).as_deref() == Some(target))
    {
        return Some(idx);
    }
    parts
        .iter()
        .position(|p| {
            p.content_type
                .as_deref()
                .is_some_and(|ct| ct.to_ascii_lowercase().contains("xml"))
        })
        .or_else(|| (!parts.is_empty()).then_some(0))
}

fn decode_part_transfer(body: Vec<u8>, encoding: Option<&str>) -> Result<Vec<u8>, MniTransportError> {
    if encoding
        .map(str::trim)
        .is_some_and(|e| e.eq_ignore_ascii_case("base64"))
    {
        let compact: Vec<u8> = body.into_iter().filter(|b| !b.is_ascii_whitespace()).collect();
        return base64::engine::general_purpose::STANDARD
            .decode(compact)
            .map_err(|_| MniTransportError::UnreadableReply);
    }
    Ok(body)
}

fn percent_decode_ascii(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex_str, 16)
        {
            out.push(char::from(val));
            i += 3;
            continue;
        }
        out.push(char::from(bytes[i]));
        i += 1;
    }
    out
}

fn extract_header_param(header: &str, key: &str) -> Option<String> {
    for part in header.split(';').skip(1) {
        let Some((name, val)) = part.split_once('=') else {
            continue;
        };
        if !name.trim().eq_ignore_ascii_case(key) {
            continue;
        }
        let trimmed = val.trim();
        let unquoted = trimmed
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(trimmed);
        if !unquoted.is_empty() {
            return Some(unquoted.to_string());
        }
    }
    None
}

fn decode_xml_bytes(bytes: &[u8], content_type: Option<&str>) -> Result<String, MniTransportError> {
    let charset = content_type
        .and_then(|ct| extract_header_param(ct, "charset"))
        .or_else(|| sniff_xml_prolog_encoding(bytes));
    if let Some(ref enc) = charset
        && is_latin1_charset(enc)
    {
        return Ok(bytes.iter().map(|&b| char::from(b)).collect());
    }
    std::str::from_utf8(bytes)
        .map(str::to_string)
        .map_err(|_| MniTransportError::UnreadableReply)
}

fn is_latin1_charset(charset: &str) -> bool {
    matches!(
        charset.trim().to_ascii_lowercase().as_str(),
        "iso-8859-1" | "iso_8859-1" | "latin1" | "latin-1" | "l1"
    )
}

fn sniff_xml_prolog_encoding(bytes: &[u8]) -> Option<String> {
    let head = &bytes[..bytes.len().min(256)];
    let ascii: String = head.iter().map(|&b| char::from(b)).collect();
    let trimmed = ascii.trim_start();
    if !trimmed.starts_with("<?xml") {
        return None;
    }
    let end = trimmed.find("?>")?;
    let prolog = &trimmed[..end];
    let idx = prolog.to_ascii_lowercase().find("encoding")?;
    let after = prolog[idx + 8..].trim_start().strip_prefix('=')?.trim_start();
    let quote = after.chars().next().filter(|&c| c == '"' || c == '\'')?;
    let rest = &after[1..];
    let close = rest.find(quote)?;
    Some(rest[..close].to_string())
}
