//! MTOM (`multipart/related`) and charset (`UTF-8`, `ISO-8859-1`, `Windows-1252`, `UTF-16`)
//! unpacking for MNI 2.2.2 replies (#457).
//!
//! Strict guarantees:
//! - Matches MIME boundaries ONLY at the start of a line (byte 0 or immediately after `\n`)
//!   followed by `\r\n`, `\n`, `--`, or EOF, so binary PDF bytes containing a boundary substring
//!   mid-line never split a receipt.
//! - Refuses unsupported `Content-Transfer-Encoding` values (such as `quoted-printable`).
//! - Applies transfer-encoding decoding to the root SOAP part as well as attachment parts.
//! - Skips a malformed/unsupported attachment part instead of discarding a valid root SOAP part,
//!   so any court protocol in the root SOAP part is still preserved (`missing_court_receipt`).

use std::collections::HashMap;

use base64::Engine;

use crate::services::court_filing::mni_send::MniTransportError;

struct MimePart {
    content_type: Option<String>,
    content_id: Option<String>,
    transfer_encoding: Option<String>,
    body: Vec<u8>,
}

/// Unpacks an HTTP reply body into `(soap_xml_utf8, cid_to_attachment_bytes)`.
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

/// Lenient byte-to-text decoding strictly for best-effort protocol salvage after a read/unpack error.
/// Handles UTF-16LE/BE (BOM or null-interleaved ASCII), UTF-8, and Windows-1252/Latin-1.
pub(super) fn decode_bytes_lenient(bytes: &[u8]) -> String {
    if let Some(text) = try_decode_utf16(bytes, None) {
        return text;
    }
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_string();
    }
    decode_windows_1252(bytes)
}

/// Best-effort text extraction for salvage when an HTTP reply was cut mid-body or failed unpacking:
/// if the payload is `multipart/related` (even without its closing boundary), extracts the first
/// part's body, decodes `base64` (tolerating a truncated trailing quartet), and applies lenient
/// charset decoding (including UTF-16LE/BE) (#457).
pub(super) fn decode_http_bytes_lenient(content_type: Option<&str>, bytes: &[u8]) -> String {
    if let Some(ct) = content_type
        && is_multipart_related(ct)
        && let Some(part_text) = salvage_cut_multipart_root(ct, bytes)
    {
        return part_text;
    }
    decode_bytes_lenient(bytes)
}

fn salvage_cut_multipart_root(content_type: &str, body: &[u8]) -> Option<String> {
    let boundary = extract_header_param(content_type, "boundary")?;
    let marker = format!("--{boundary}").into_bytes();
    let positions = find_line_start_boundaries(body, &marker);
    let first = *positions.first()?;
    let start = first + marker.len();
    if body[start..].starts_with(b"--") {
        return None;
    }
    let end = positions.get(1).copied().unwrap_or(body.len());
    let chunk = trim_trailing_crlf(trim_leading_crlf(&body[start..end]));
    let part = parse_single_mime_part(chunk)?;
    let decoded = decode_part_transfer_lenient(&part.body, part.transfer_encoding.as_deref());
    Some(decode_bytes_lenient(&decoded))
}

fn decode_part_transfer_lenient(body: &[u8], encoding: Option<&str>) -> Vec<u8> {
    let is_b64 = encoding.is_some_and(|e| e.trim().eq_ignore_ascii_case("base64"));
    if !is_b64 {
        return body.to_vec();
    }
    let compact: Vec<u8> = body.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
    let aligned_len = compact.len() - (compact.len() % 4);
    if aligned_len == 0 {
        return body.to_vec();
    }
    base64::engine::general_purpose::STANDARD
        .decode(&compact[..aligned_len])
        .unwrap_or_else(|_| body.to_vec())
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
    let mut xml = None;
    let mut attachments = HashMap::new();
    for (idx, part) in parts.into_iter().enumerate() {
        if idx == root_idx {
            let root_bytes = decode_part_transfer(part.body, part.transfer_encoding.as_deref())?;
            xml = Some(decode_xml_bytes(&root_bytes, part.content_type.as_deref())?);
            continue;
        }
        if let Some(cid) = part.content_id
            && let Ok(decoded) = decode_part_transfer(part.body, part.transfer_encoding.as_deref())
        {
            attachments.insert(normalize_cid(&cid), decoded);
        }
    }
    Ok((xml.ok_or(MniTransportError::UnreadableReply)?, attachments))
}

fn split_mime_parts(body: &[u8], boundary: &str) -> Result<Vec<MimePart>, MniTransportError> {
    let marker = format!("--{boundary}").into_bytes();
    let positions = find_line_start_boundaries(body, &marker);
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

/// Matches `--{boundary}` ONLY at start of a line (offset 0 or immediately after `\n`) and followed
/// by `\r\n`, `\n`, `--` (closing delimiter), or end-of-input (ignoring trailing spaces/tabs).
fn find_line_start_boundaries(body: &[u8], marker: &[u8]) -> Vec<usize> {
    let mut positions = Vec::new();
    let mut line_start = 0usize;
    while line_start < body.len() {
        if body[line_start..].starts_with(marker) && is_valid_boundary_suffix(&body[line_start + marker.len()..]) {
            positions.push(line_start);
        }
        match body[line_start..].iter().position(|&b| b == b'\n') {
            Some(rel) => line_start += rel + 1,
            None => break,
        }
    }
    positions
}

fn is_valid_boundary_suffix(rest: &[u8]) -> bool {
    let rest = rest.strip_prefix(b"--").unwrap_or(rest);
    let trimmed = skip_horizontal_ws(rest);
    trimmed.is_empty() || trimmed.starts_with(b"\r\n") || trimmed.starts_with(b"\n")
}

fn skip_horizontal_ws(mut bytes: &[u8]) -> &[u8] {
    while let Some((&first, rest)) = bytes.split_first() {
        if first == b' ' || first == b'\t' {
            bytes = rest;
        } else {
            break;
        }
    }
    bytes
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

/// Decodes supported MIME transfer encodings (`7bit`, `8bit`, `binary`, `base64`); refuses all
/// unsupported encodings (such as `quoted-printable`) so undecoded bytes are never accepted as proof.
fn decode_part_transfer(body: Vec<u8>, encoding: Option<&str>) -> Result<Vec<u8>, MniTransportError> {
    let Some(enc) = encoding.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(body);
    };
    match enc.to_ascii_lowercase().as_str() {
        "7bit" | "8bit" | "binary" => Ok(body),
        "base64" => {
            let compact: Vec<u8> = body.into_iter().filter(|b| !b.is_ascii_whitespace()).collect();
            base64::engine::general_purpose::STANDARD
                .decode(compact)
                .map_err(|_| MniTransportError::UnreadableReply)
        }
        _ => Err(MniTransportError::UnreadableReply),
    }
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
    if let Some(text) = try_decode_utf16(bytes, charset.as_deref()) {
        return Ok(text);
    }
    if let Some(ref enc) = charset {
        let lower = enc.trim().to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "iso-8859-1" | "iso_8859-1" | "latin1" | "latin-1" | "l1"
        ) {
            return Ok(bytes.iter().map(|&b| char::from(b)).collect());
        }
        if matches!(lower.as_str(), "windows-1252" | "cp1252") {
            return Ok(decode_windows_1252(bytes));
        }
    }
    let clean = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    std::str::from_utf8(clean)
        .map(str::to_string)
        .map_err(|_| MniTransportError::UnreadableReply)
}

fn try_decode_utf16(bytes: &[u8], charset: Option<&str>) -> Option<String> {
    let (is_le, slice) = if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        (true, rest)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        (false, rest)
    } else if bytes.starts_with(&[b'<', 0x00]) || charset.is_some_and(|c| c.eq_ignore_ascii_case("utf-16le")) {
        (true, bytes)
    } else if bytes.starts_with(&[0x00, b'<']) || charset.is_some_and(|c| c.eq_ignore_ascii_case("utf-16be")) {
        (false, bytes)
    } else {
        return None;
    };
    let units: Vec<u16> = slice
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| {
            if is_le {
                u16::from_le_bytes(pair)
            } else {
                u16::from_be_bytes(pair)
            }
        })
        .collect();
    Some(String::from_utf16_lossy(&units))
}

fn decode_windows_1252(bytes: &[u8]) -> String {
    const CP1252_HIGH: [char; 32] = [
        '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02C6}',
        '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}', '\u{0090}', '\u{2018}',
        '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}',
        '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
    ];
    bytes
        .iter()
        .map(|&b| {
            if (0x80..=0x9F).contains(&b) {
                CP1252_HIGH[(b - 0x80) as usize]
            } else {
                char::from(b)
            }
        })
        .collect()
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
