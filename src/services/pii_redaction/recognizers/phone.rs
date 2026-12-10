//! Brazilian phone numbers, validated by `br_phone::normalize_phone` (assigned DDD, 8 or 9 digit subscriber).

use super::{Span, starts_run};
use crate::services::pii_redaction::map::Kind;
use crate::support::br_phone;

const MAX_LEN: usize = 22;
const MIN_LEN: usize = 8;

fn is_phone_char(byte: u8) -> bool {
    byte.is_ascii_digit() || matches!(byte, b' ' | b'(' | b')' | b'-' | b'+')
}

pub(super) fn find(text: &str) -> Vec<Span> {
    let bytes = text.as_bytes();
    let opens = |i: usize| matches!(bytes[i], b'0'..=b'9' | b'+' | b'(');
    let mut spans = Vec::new();
    let mut resume = 0;
    for start in (0..bytes.len()).filter(|&i| opens(i) && starts_run(bytes, i)) {
        if start < resume {
            continue;
        }
        if let Some(end) = longest_valid(text, start) {
            spans.push(Span {
                start,
                end,
                kind: Kind::Phone,
            });
            resume = end;
        }
    }
    spans
}

/// Longest candidate from `start` that ends on a digit or `)`, is not glued to more digits, and validates.
fn longest_valid(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let window = bytes[start..]
        .iter()
        .take(MAX_LEN)
        .take_while(|b| is_phone_char(**b))
        .count();
    (MIN_LEN..=window).rev().map(|len| start + len).find(|&end| {
        let last = bytes[end - 1];
        let ends_cleanly = (last.is_ascii_digit() || last == b')') && !bytes.get(end).is_some_and(u8::is_ascii_digit);
        ends_cleanly && br_phone::normalize_phone(&text[start..end]).is_some()
    })
}
