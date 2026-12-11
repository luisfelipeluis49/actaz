//! Stateless per-call placeholder map: `redact` and `restore`.

use std::collections::HashMap;

use super::recognizers::{self, Span};

/// What a placeholder stands for. `Literal` escapes placeholder-shaped text that was already in the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Cpf,
    Cnpj,
    Oab,
    Cnj,
    Email,
    Phone,
    Literal,
}

pub(super) const ALL_KINDS: [Kind; 7] = [
    Kind::Cpf,
    Kind::Cnpj,
    Kind::Oab,
    Kind::Cnj,
    Kind::Email,
    Kind::Phone,
    Kind::Literal,
];

impl Kind {
    pub(super) fn tag(self) -> &'static str {
        match self {
            Self::Cpf => "CPF",
            Self::Cnpj => "CNPJ",
            Self::Oab => "OAB",
            Self::Cnj => "CNJ",
            Self::Email => "EMAIL",
            Self::Phone => "PHONE",
            Self::Literal => "LIT",
        }
    }
}

/// Placeholder to original text, numbered per kind by first appearance. Deliberately not `Debug`,
/// `Clone` or `Serialize`: it holds real personal data and lives only for one provider call.
#[derive(Default)]
pub struct PlaceholderMap {
    originals: HashMap<String, String>,
    by_value: HashMap<(Kind, String), String>,
    counters: HashMap<Kind, usize>,
}

impl PlaceholderMap {
    pub(super) fn original(&self, placeholder: &str) -> Option<&str> {
        self.originals.get(placeholder).map(String::as_str)
    }

    fn placeholder_for(&mut self, kind: Kind, value: &str) -> String {
        if let Some(existing) = self.by_value.get(&(kind, value.to_string())) {
            return existing.clone();
        }
        let counter = self.counters.entry(kind).or_insert(0);
        *counter += 1;
        let placeholder = format!("[{}_{}]", kind.tag(), counter);
        self.originals.insert(placeholder.clone(), value.to_string());
        self.by_value.insert((kind, value.to_string()), placeholder.clone());
        placeholder
    }
}

/// Replaces every recognised identifier in `text` with a placeholder recorded in `map`.
pub fn redact(text: &str, map: &mut PlaceholderMap) -> String {
    let spans = recognizers::find_spans(text);
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    for Span { start, end, kind } in spans {
        out.push_str(&text[cursor..start]);
        out.push_str(&map.placeholder_for(kind, &text[start..end]));
        cursor = end;
    }
    out.push_str(&text[cursor..]);
    out
}

/// Single pass: placeholders known to `map` become their original text. Unknown ones (a model invention)
/// stay untouched, and restored text is never scanned again.
pub fn restore(text: &str, map: &PlaceholderMap) -> String {
    restore_with(text, map, false)
}

/// Like [`restore`]; with `json_mode` each original is JSON string-escaped so structured output stays valid.
pub(super) fn restore_with(text: &str, map: &PlaceholderMap, json_mode: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    for (start, end) in recognizers::placeholder_spans(text) {
        let Some(original) = map.original(&text[start..end]) else {
            continue;
        };
        out.push_str(&text[cursor..start]);
        push_original(&mut out, original, json_mode);
        cursor = end;
    }
    out.push_str(&text[cursor..]);
    out
}

fn push_original(out: &mut String, original: &str, json_mode: bool) {
    if !json_mode {
        out.push_str(original);
        return;
    }
    let quoted = serde_json::to_string(original).unwrap_or_default();
    out.push_str(quoted.trim_matches('"'));
}
