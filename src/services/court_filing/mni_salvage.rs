//! Lenient protocol salvage and XML entity decoding for partial, malformed, or cut MNI replies (#457).
//!
//! Any protocol extracted through this module is ALWAYS marked `protocol_unconfirmed = true`
//! because it did not come from a cleanly validated `sucesso=true` SOAP envelope.

use crate::services::court_filing::mni_mtom::{decode_bytes_lenient, decode_http_bytes_lenient};
use crate::services::court_filing::mni_schema::strip_invalid_xml_chars;
use crate::services::court_filing::mni_send::MniTransportError;

pub(super) const MAX_XML_DEPTH: usize = 64;
pub const MAX_COURT_MESSAGE_CHARS: usize = 300;
const PROTOCOL_TAG: &str = "protocoloRecebimento";

/// Sanitizes the court's `<mensagem>` for safe display as quoted text: removes control & BiDi
/// override and zero-width characters, collapses whitespace runs, trims, and caps length at 300 characters.
pub fn sanitize_court_message(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    let mut cleaned = String::with_capacity(raw.len().min(MAX_COURT_MESSAGE_CHARS + 16));
    let mut prev_ws = true;
    for ch in raw.chars() {
        if is_invisible(ch) || ch.is_whitespace() {
            if !prev_ws {
                cleaned.push(' ');
                prev_ws = true;
            }
            continue;
        }
        cleaned.push(ch);
        prev_ws = false;
    }
    truncate_court_message(cleaned.trim())
}

/// Control, soft-hyphen, zero-width and text-direction characters: a reader cannot see them.
fn is_invisible(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{00AD}'
                | '\u{061C}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
        )
}

fn truncate_court_message(trimmed: &str) -> Option<String> {
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.chars().count() <= MAX_COURT_MESSAGE_CHARS {
        return Some(trimmed.to_string());
    }
    let truncated: String = trimmed.chars().take(MAX_COURT_MESSAGE_CHARS).collect();
    Some(format!("{}…", truncated.trim_end()))
}

/// Returns `true` iff `raw` is a plausible non-placeholder court protocol (contains at least one
/// non-zero ASCII digit `'1'..='9'` and is at most 120 chars after trimming).
pub fn is_plausible_protocol(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty() && trimmed.chars().count() <= 120 && trimmed.bytes().any(|b| (b'1'..=b'9').contains(&b))
}

pub(super) fn normalize_protocol_candidate(raw: Option<&str>) -> Option<String> {
    let cleaned = strip_invalid_xml_chars(raw?.trim());
    let trimmed = cleaned.trim();
    if !is_plausible_protocol(trimmed) {
        return None;
    }
    Some(trimmed.to_string())
}

pub(super) fn unconfirmed_handoff_or(
    protocol: Option<String>,
    secondary_protocol: Option<String>,
    code: &'static str,
    court_message: Option<String>,
    fallback: MniTransportError,
) -> MniTransportError {
    match protocol {
        Some(protocol_number) => MniTransportError::HandoffWithProtocol {
            code,
            protocol_number,
            protocol_unconfirmed: true,
            secondary_protocol,
            court_message,
            filed_at: None,
        },
        None => fallback,
    }
}

/// Salvages up to two distinct plausible protocols from raw (possibly cut or mislabelled) bytes, always
/// marked UNCONFIRMED. Also unwraps cut `multipart/related` root parts (UTF-16/base64).
pub fn salvage_from_http_bytes_or(
    content_type: Option<&str>,
    raw_bytes: &[u8],
    code: &'static str,
    fallback: MniTransportError,
) -> MniTransportError {
    let text = decode_http_bytes_lenient(content_type, raw_bytes);
    salvage_unconfirmed_from_xml(&text, code)
        .or_else(|| {
            if content_type.is_some() {
                salvage_unconfirmed_from_xml(&decode_bytes_lenient(raw_bytes), code)
            } else {
                None
            }
        })
        .unwrap_or(fallback)
}

pub(super) fn salvage_unconfirmed_from_xml(xml: &str, code: &'static str) -> Option<MniTransportError> {
    let (first, second) = salvage_protocols_from_partial_xml(xml);
    first.map(|protocol_number| MniTransportError::HandoffWithProtocol {
        code,
        protocol_number,
        protocol_unconfirmed: true,
        secondary_protocol: second,
        court_message: None,
        filed_at: None,
    })
}

/// Scans arbitrary text (including cut MTOM/multipart payloads or fragments) for up to two
/// distinct `<...:protocoloRecebimento>VALUE</...:protocoloRecebimento>` elements.
fn salvage_protocols_from_partial_xml(text: &str) -> (Option<String>, Option<String>) {
    let mut found: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some((value, next)) = find_next_protocol_element(rest) {
        rest = next;
        if let Some(proto) = normalize_protocol_candidate(Some(&value))
            && !found.contains(&proto)
        {
            found.push(proto);
            if found.len() >= 2 {
                break;
            }
        }
    }
    let mut iter = found.into_iter();
    (iter.next(), iter.next())
}

fn find_next_protocol_element(mut text: &str) -> Option<(String, &str)> {
    while let Some(lt) = text.find('<') {
        let after_lt = &text[lt + 1..];
        if let Some(after_open) = match_protocol_open_tag(after_lt) {
            if let Some((inner, after_close)) = split_before_protocol_close_tag(after_open) {
                let decoded = extract_salvage_text(inner);
                return Some((decoded, after_close));
            }
            return None;
        }
        text = after_lt;
    }
    None
}

fn match_protocol_open_tag(after_lt: &str) -> Option<&str> {
    let gt = after_lt.find('>')?;
    let header = &after_lt[..gt];
    if header.starts_with('/') || header.starts_with('!') || header.starts_with('?') || header.ends_with('/') {
        return None;
    }
    let tag_name = header.split(|c: char| c.is_ascii_whitespace()).next()?;
    let local = tag_name.rsplit(':').next()?;
    if local != PROTOCOL_TAG {
        return None;
    }
    Some(&after_lt[gt + 1..])
}

fn split_before_protocol_close_tag(after_open: &str) -> Option<(&str, &str)> {
    let mut offset = 0usize;
    while let Some(rel) = after_open[offset..].find("</") {
        let pos = offset + rel;
        let rest = &after_open[pos + 2..];
        let gt = rest.find('>')?;
        let close_name = rest[..gt].trim();
        if close_name.rsplit(':').next() == Some(PROTOCOL_TAG) {
            return Some((&after_open[..pos], &rest[gt + 1..]));
        }
        offset = pos + 2;
    }
    None
}

fn extract_salvage_text(mut inner: &str) -> String {
    let mut out = String::new();
    while !inner.is_empty() {
        if let Some(rest) = inner.strip_prefix("<![CDATA[") {
            let Some(end) = rest.find("]]>") else { break };
            out.push_str(&rest[..end]);
            inner = &rest[end + 3..];
        } else if inner.starts_with('<') {
            return String::new();
        } else {
            let next = inner.find('<').unwrap_or(inner.len());
            out.push_str(&unescape_xml_entities(&inner[..next]));
            inner = &inner[next..];
        }
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_court_message_strips_controls_bidi_and_caps_length() {
        assert_eq!(sanitize_court_message(Some("   \r\n\t  ")), None);
        let raw = "Processo\u{202E}\x07\n\t   baixado   definitivamente";
        assert_eq!(
            sanitize_court_message(Some(raw)).as_deref(),
            Some("Processo baixado definitivamente")
        );
        assert_eq!(
            sanitize_court_message(Some("\u{FEFF}Proto\u{200B}colo\u{00AD}\u{061C}")).as_deref(),
            Some("Proto colo")
        );
        let long = "a".repeat(MAX_COURT_MESSAGE_CHARS + 50);
        let capped = sanitize_court_message(Some(&long)).expect("capped");
        assert!(capped.ends_with('…'));
        assert_eq!(capped.chars().count(), MAX_COURT_MESSAGE_CHARS + 1);
    }
}
