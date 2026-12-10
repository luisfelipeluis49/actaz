//! Recognizers. Each one proposes candidate spans and validates them with the check digits (or section
//! lists) of `src/support`, so look-alike digit runs stay readable. Overlaps resolve earliest start first,
//! then longest, then by kind priority.

mod digits;
mod email;
mod literal;
mod oab;
mod phone;

use super::map::Kind;

pub(super) use literal::placeholder_spans;

#[derive(Clone, Copy, Debug)]
pub(super) struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

impl Span {
    pub(super) fn new(start: usize, end: usize, kind: Kind) -> Self {
        Self { start, end, kind }
    }

    fn len(&self) -> usize {
        self.end - self.start
    }
}

fn priority(kind: Kind) -> u8 {
    match kind {
        Kind::Literal => 0,
        Kind::Cnj => 1,
        Kind::Cnpj => 2,
        Kind::Cpf => 3,
        Kind::Oab => 4,
        Kind::Email => 5,
        Kind::Phone => 6,
    }
}

/// Non-overlapping spans to redact, in text order.
pub(super) fn find_spans(text: &str) -> Vec<Span> {
    let mut candidates = digits::find(text);
    candidates.extend(phone::find(text));
    candidates.extend(email::find(text));
    candidates.extend(oab::find(text));
    candidates.extend(literal::find(text));
    candidates.sort_by_key(|s| (s.start, std::cmp::Reverse(s.len()), priority(s.kind)));
    let mut accepted: Vec<Span> = Vec::new();
    for span in candidates {
        if accepted.last().is_none_or(|last| span.start >= last.end) {
            accepted.push(span);
        }
    }
    accepted
}

pub(super) fn is_digit_at(bytes: &[u8], index: usize) -> bool {
    bytes.get(index).is_some_and(u8::is_ascii_digit)
}

/// A digit run starts here: the previous byte is not a digit.
pub(super) fn starts_run(bytes: &[u8], index: usize) -> bool {
    index == 0 || !bytes[index - 1].is_ascii_digit()
}
