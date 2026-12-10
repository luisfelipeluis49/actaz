//! OAB registrations. There is no check digit, so a match needs the `OAB` keyword next to a valid section
//! (`OAB/SP 123.456`, `OAB 123456/SP`, `OAB-SP nº 12345A`).

use super::Span;
use crate::services::pii_redaction::map::Kind;
use crate::support::oab;

pub(super) fn find(text: &str) -> Vec<Span> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    for start in (0..bytes.len().saturating_sub(2)).filter(|&i| keyword_at(bytes, i)) {
        if let Some(end) = registration_end(text, start + 3) {
            spans.push(Span {
                start,
                end,
                kind: Kind::Oab,
            });
        }
    }
    spans
}

fn keyword_at(bytes: &[u8], i: usize) -> bool {
    let word = bytes[i..].len() >= 3 && bytes[i..i + 3].eq_ignore_ascii_case(b"OAB");
    let before = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
    let after = !bytes.get(i + 3).is_some_and(u8::is_ascii_alphabetic);
    word && before && after
}

fn registration_end(text: &str, from: usize) -> Option<usize> {
    let at = skip_noise(text.as_bytes(), from);
    section_then_number(text, at).or_else(|| number_then_section(text, at))
}

/// Separators and the "nº" marker between the pieces.
fn skip_noise(bytes: &[u8], mut i: usize) -> usize {
    let is_sep = |b: &u8| matches!(b, b' ' | b'/' | b'-' | b':' | b'.');
    while bytes.get(i).is_some_and(is_sep) {
        i += 1;
    }
    if bytes.get(i).is_some_and(|b| matches!(b, b'n' | b'N')) {
        i += 1;
        while bytes
            .get(i)
            .is_some_and(|b| matches!(b, b'r' | b'R' | b'o' | b'O' | b'.'))
        {
            i += 1;
        }
        if text_starts(bytes, i, "º") || text_starts(bytes, i, "°") {
            i += 2;
        }
    }
    while bytes.get(i).is_some_and(is_sep) {
        i += 1;
    }
    i
}

fn text_starts(bytes: &[u8], i: usize, marker: &str) -> bool {
    bytes.get(i..).is_some_and(|rest| rest.starts_with(marker.as_bytes()))
}

fn section_at(text: &str, i: usize) -> Option<usize> {
    let code = text.get(i..i + 2)?;
    let boundary = !text.as_bytes().get(i + 2).is_some_and(u8::is_ascii_alphabetic);
    (boundary && oab::is_oab_section(&code.to_ascii_uppercase())).then_some(i + 2)
}

fn number_at(text: &str, i: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut end = i;
    while bytes
        .get(end)
        .is_some_and(|b| b.is_ascii_digit() || (*b == b'.' && super::is_digit_at(bytes, end + 1)))
    {
        end += 1;
    }
    let suffix = bytes.get(end).is_some_and(u8::is_ascii_alphabetic)
        && !bytes.get(end + 1).is_some_and(u8::is_ascii_alphanumeric);
    let end = if suffix && end > i { end + 1 } else { end };
    (end > i && oab::normalize_number(&text[i..end]).is_some()).then_some(end)
}

fn section_then_number(text: &str, at: usize) -> Option<usize> {
    let after_section = section_at(text, at)?;
    number_at(text, skip_noise(text.as_bytes(), after_section))
}

fn number_then_section(text: &str, at: usize) -> Option<usize> {
    let after_number = number_at(text, at)?;
    section_at(text, skip_noise(text.as_bytes(), after_number))
}
