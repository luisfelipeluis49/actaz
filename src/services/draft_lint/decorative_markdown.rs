use std::sync::OnceLock;

use regex::Regex;

use super::span::SpanCursor;
use super::{DraftLintHint, RULE_DECORATIVE_MARKDOWN};

const RULE_LABEL: &str = "Formatação decorativa excessiva";
const HEADING_EXPLANATION: &str = "Excesso de subtítulos Markdown (###/####) em peça jurídica. Prefira numeração forense simples (ex.: I - DOS FATOS, 1. Do Direito).";
const BOLD_EXPLANATION: &str = "Uso excessivo de negrito inline (**...**). Reduza destaques artificiais para manter a sobriedade da redação jurídica.";
const EMOJI_EXPLANATION: &str =
    "Uso de emoji decorativo em minuta jurídica. Remova símbolos gráficos antes de protocolar ou enviar ao cliente.";

const MIN_DECORATIVE_HEADINGS: usize = 3;

fn heading_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^[ \t]*#{3,6}[ \t]+\S[^\n]*").expect("valid heading regex"))
}

fn bold_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\*\*[^*\n]{1,120}\*\*").expect("valid bold regex"))
}

fn emoji_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[✅🔹📌⚖💡🚀✨🔥🎯📋📝👉⚠❌✔➡]\u{fe0f}?").expect("valid emoji regex"))
}

pub(super) fn collect(text: &str, max_bold_spans_before_flag: usize, max_hints: usize, out: &mut Vec<DraftLintHint>) {
    collect_headings(text, max_hints, out);
    collect_bold_runs(text, max_bold_spans_before_flag, max_hints, out);
    collect_emojis(text, max_hints, out);
}

fn collect_headings(text: &str, max_hints: usize, out: &mut Vec<DraftLintHint>) {
    let take_limit = max_hints.max(MIN_DECORATIVE_HEADINGS);
    let matches: Vec<_> = heading_regex().find_iter(text).take(take_limit).collect();
    if matches.len() < MIN_DECORATIVE_HEADINGS {
        return;
    }
    let mut cursor = SpanCursor::new();
    for m in matches.into_iter().take(max_hints) {
        let trimmed = m.as_str().trim_start_matches([' ', '\t']);
        let offset = m.as_str().len() - trimmed.len();
        out.push(cursor.hint_from_bytes(
            text,
            m.start() + offset,
            m.end(),
            RULE_DECORATIVE_MARKDOWN,
            RULE_LABEL,
            HEADING_EXPLANATION,
        ));
    }
}

fn collect_bold_runs(text: &str, threshold: usize, max_hints: usize, out: &mut Vec<DraftLintHint>) {
    if threshold == 0 {
        return;
    }
    let take_limit = max_hints.max(threshold);
    let matches: Vec<_> = bold_regex().find_iter(text).take(take_limit).collect();
    if matches.len() < threshold {
        return;
    }
    let mut cursor = SpanCursor::new();
    for m in matches.into_iter().take(max_hints) {
        out.push(cursor.hint_from_bytes(
            text,
            m.start(),
            m.end(),
            RULE_DECORATIVE_MARKDOWN,
            RULE_LABEL,
            BOLD_EXPLANATION,
        ));
    }
}

fn collect_emojis(text: &str, max_hints: usize, out: &mut Vec<DraftLintHint>) {
    let mut cursor = SpanCursor::new();
    for m in emoji_regex().find_iter(text).take(max_hints) {
        out.push(cursor.hint_from_bytes(
            text,
            m.start(),
            m.end(),
            RULE_DECORATIVE_MARKDOWN,
            RULE_LABEL,
            EMOJI_EXPLANATION,
        ));
    }
}
