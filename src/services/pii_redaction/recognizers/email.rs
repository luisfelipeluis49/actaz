//! E-mail addresses. The character set excludes quotes and backslashes, so a restored address can never
//! break JSON string syntax.

use super::Span;
use crate::services::pii_redaction::map::Kind;

fn is_local(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'%' | b'+' | b'-')
}

fn is_domain(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-')
}

pub(super) fn find(text: &str) -> Vec<Span> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut resume = 0;
    for at in (0..bytes.len()).filter(|&i| bytes[i] == b'@') {
        if let Some(span) = around(text, at).filter(|span| span.start >= resume) {
            resume = span.end;
            spans.push(span);
        }
    }
    spans
}

fn around(text: &str, at: usize) -> Option<Span> {
    let bytes = text.as_bytes();
    let mut start = at;
    while start > 0 && is_local(bytes[start - 1]) {
        start -= 1;
    }
    while bytes.get(start).is_some_and(|b| matches!(b, b'.' | b'-')) {
        start += 1;
    }
    let mut end = at + 1;
    while end < bytes.len() && is_domain(bytes[end]) {
        end += 1;
    }
    while end > at + 1 && matches!(bytes[end - 1], b'.' | b'-') {
        end -= 1;
    }
    (start < at && valid_domain(&text[at + 1..end])).then_some(Span {
        start,
        end,
        kind: Kind::Email,
    })
}

fn valid_domain(domain: &str) -> bool {
    let labels: Vec<&str> = domain.split('.').collect();
    let tld_ok = labels
        .last()
        .is_some_and(|tld| tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()));
    labels.len() >= 2 && tld_ok && labels.iter().all(|label| !label.is_empty() && !label.starts_with('-'))
}
