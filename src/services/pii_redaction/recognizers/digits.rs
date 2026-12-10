//! CPF, CNPJ and CNJ number candidates: fixed layouts (masked or bare digits) validated by check digits.

use super::{Span, is_digit_at, starts_run};
use crate::services::pii_redaction::map::Kind;
use crate::support::{br_documents, cnj};

struct Layout {
    pattern: &'static str,
    kind: Kind,
    valid: fn(&str) -> bool,
}

const LAYOUTS: [Layout; 6] = [
    Layout {
        pattern: "ddddddd-dd.dddd.d.dd.dddd",
        kind: Kind::Cnj,
        valid: valid_cnj,
    },
    Layout {
        pattern: "dddddddddddddddddddd",
        kind: Kind::Cnj,
        valid: valid_cnj,
    },
    Layout {
        pattern: "dd.ddd.ddd/dddd-dd",
        kind: Kind::Cnpj,
        valid: valid_cnpj,
    },
    Layout {
        pattern: "dddddddddddddd",
        kind: Kind::Cnpj,
        valid: valid_cnpj,
    },
    Layout {
        pattern: "ddd.ddd.ddd-dd",
        kind: Kind::Cpf,
        valid: valid_cpf,
    },
    Layout {
        pattern: "ddddddddddd",
        kind: Kind::Cpf,
        valid: valid_cpf,
    },
];

fn valid_cnj(text: &str) -> bool {
    cnj::CnjNumber::parse(text).is_ok()
}

fn valid_cnpj(text: &str) -> bool {
    br_documents::parse_cnpj(text).is_some()
}

fn valid_cpf(text: &str) -> bool {
    br_documents::parse_cpf(text).is_some()
}

pub(super) fn find(text: &str) -> Vec<Span> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    for start in (0..bytes.len()).filter(|&i| bytes[i].is_ascii_digit() && starts_run(bytes, i)) {
        spans.extend(LAYOUTS.iter().filter_map(|layout| match_at(text, start, layout)));
    }
    spans
}

fn match_at(text: &str, start: usize, layout: &Layout) -> Option<Span> {
    let bytes = text.as_bytes();
    let end = start + layout.pattern.len();
    let fits = layout
        .pattern
        .bytes()
        .enumerate()
        .all(|(offset, shape)| match (shape, bytes.get(start + offset)) {
            (b'd', Some(found)) => found.is_ascii_digit(),
            (literal, Some(found)) => literal == *found,
            _ => false,
        });
    let valid = fits && !is_digit_at(bytes, end) && (layout.valid)(&text[start..end]);
    valid.then_some(Span {
        start,
        end,
        kind: layout.kind,
    })
}
