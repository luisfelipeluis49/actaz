//! Placeholder-shaped tokens: `[CPF_1]`, `[LIT_3]`. Found in input they are escaped (so they can never restore
//! to a wrong value); found in model output they are looked up in the map.

use super::Span;
use crate::services::pii_redaction::map::{ALL_KINDS, Kind};

pub(super) fn find(text: &str) -> Vec<Span> {
    placeholder_spans(text)
        .into_iter()
        .map(|(start, end)| Span {
            start,
            end,
            kind: Kind::Literal,
        })
        .collect()
}

/// Byte ranges of every `[TAG_n]` token in `text`.
pub(crate) fn placeholder_spans(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    for start in (0..bytes.len()).filter(|&i| bytes[i] == b'[') {
        if let Some(close) = token_end(&text[start..]) {
            spans.push((start, start + close));
        }
    }
    spans
}

fn token_end(rest: &str) -> Option<usize> {
    let close = rest.find(']')?;
    let inner = &rest[1..close];
    let (tag, number) = inner.rsplit_once('_')?;
    let known = ALL_KINDS.iter().any(|kind| kind.tag() == tag);
    let numeric = !number.is_empty() && number.len() <= 6 && number.bytes().all(|b| b.is_ascii_digit());
    (known && numeric).then_some(close + 1)
}
