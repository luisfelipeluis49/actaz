use std::sync::OnceLock;

use regex::Regex;

use super::span::SpanCursor;
use super::{DraftLintHint, RULE_REPEATED_REEXPLAINING};

const RULE_LABEL: &str = "Reexplicação repetitiva";
const EXPLANATION: &str = "Marcador de reformulação repetido no mesmo rascunho. Verifique se o trecho apenas repete argumento já exposto anteriormente.";

const PATTERN: &str =
    r"(?i)\b(?:em outras palavras|ou seja|isto é|dito de outro modo|em resumo|em síntese|em suma)\s*,";

fn regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(PATTERN).expect("valid repeated_reexplaining regex"))
}

pub(super) fn collect(text: &str, threshold: usize, max_hints: usize, out: &mut Vec<DraftLintHint>) {
    if threshold == 0 {
        return;
    }
    let take_limit = (threshold - 1).saturating_add(max_hints);
    let matches: Vec<_> = regex().find_iter(text).take(take_limit).collect();
    if matches.len() < threshold {
        return;
    }
    let mut cursor = SpanCursor::new();
    for m in matches.into_iter().skip(threshold - 1).take(max_hints) {
        out.push(cursor.hint_from_bytes(
            text,
            m.start(),
            m.end(),
            RULE_REPEATED_REEXPLAINING,
            RULE_LABEL,
            EXPLANATION,
        ));
    }
}
