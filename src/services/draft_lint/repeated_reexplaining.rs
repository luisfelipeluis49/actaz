use std::sync::OnceLock;

use regex::Regex;

use super::span::hint_from_bytes;
use super::{DraftLintHint, RULE_REPEATED_REEXPLAINING};

const RULE_LABEL: &str = "Reexplicação repetitiva";
const EXPLANATION: &str = "Marcador de reformulação repetido no mesmo rascunho. Verifique se o trecho apenas repete argumento já exposto anteriormente.";

const PATTERN: &str = r"(?i)\b(?:em outras palavras|ou seja|isto é|dito de outro modo|em resumo|em síntese)\s*,";

fn regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(PATTERN).expect("valid repeated_reexplaining regex"))
}

pub(super) fn collect(text: &str, threshold: usize, out: &mut Vec<DraftLintHint>) {
    if threshold == 0 {
        return;
    }
    let matches: Vec<_> = regex().find_iter(text).collect();
    if matches.len() < threshold {
        return;
    }
    for m in matches.into_iter().skip(threshold - 1) {
        out.push(hint_from_bytes(
            text,
            RULE_REPEATED_REEXPLAINING,
            RULE_LABEL,
            EXPLANATION,
            m.start(),
            m.end(),
        ));
    }
}
