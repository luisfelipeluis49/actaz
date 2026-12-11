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
    (0..bytes.len())
        .filter(|&i| bytes[i] == b'@')
        .filter_map(|at| around(text, at))
        .collect()
}

/// Start of the local part: walks left over local characters, then skips leading dots and hyphens.
fn local_start(bytes: &[u8], at: usize) -> usize {
    let mut start = at;
    while start > 0 && is_local(bytes[start - 1]) {
        start -= 1;
    }
    while bytes.get(start).is_some_and(|b| matches!(b, b'.' | b'-')) {
        start += 1;
    }
    start
}

/// End of the domain: walks right over domain characters, then drops trailing dots and hyphens.
fn domain_end(bytes: &[u8], at: usize) -> usize {
    let mut end = at + 1;
    while end < bytes.len() && is_domain(bytes[end]) {
        end += 1;
    }
    while end > at + 1 && matches!(bytes[end - 1], b'.' | b'-') {
        end -= 1;
    }
    end
}

fn around(text: &str, at: usize) -> Option<Span> {
    let start = local_start(text.as_bytes(), at);
    let end = domain_end(text.as_bytes(), at);
    (start < at && valid_domain(&text[at + 1..end])).then(|| Span::new(start, end, Kind::Email))
}

fn valid_domain(domain: &str) -> bool {
    let labels: Vec<&str> = domain.split('.').collect();
    let tld_ok = labels
        .last()
        .is_some_and(|tld| tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()));
    labels.len() >= 2 && tld_ok && labels.iter().all(|label| !label.is_empty() && !label.starts_with('-'))
}
