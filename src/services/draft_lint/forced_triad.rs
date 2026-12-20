use std::sync::OnceLock;

use regex::Regex;

use super::span::SpanCursor;
use super::{DraftLintHint, RULE_FORCED_TRIAD};

const RULE_LABEL: &str = "Tríade retórica artificial";
const EXPLANATION: &str = "Estrutura retórica artificial típica de IA (antítese padronizada ou tríade de adjetivos genéricos). Reescreva de forma direta e técnica.";

const BUZZWORDS: &str = concat!(
    "claro|clara|claros|claras|",
    "objetivo|objetiva|objetivos|objetivas|",
    "transparente|transparentes|",
    "rápido|rápida|rápidos|rápidas|",
    "célere|céleres|",
    "eficiente|eficientes|",
    "eficaz|eficazes|",
    "efetivo|efetiva|efetivos|efetivas|",
    "seguro|segura|seguros|seguras|",
    "robusto|robusta|robustos|robustas|",
    "escalável|escaláveis|",
    "resiliente|resilientes|",
    "estratégico|estratégica|estratégicos|estratégicas|",
    "abrangente|abrangentes|",
    "sólido|sólida|sólidos|sólidas|",
    "consistente|consistentes|",
    "fundamentado|fundamentada|fundamentados|fundamentadas|",
    "inovador|inovadora|inovadores|inovadoras|",
    "assertivo|assertiva|assertivos|assertivas|",
    "coeso|coesa|coesos|coesas|",
    "integrado|integrada|integrados|integradas|",
    "estruturado|estruturada|estruturados|estruturadas|",
    "moderno|moderna|modernos|modernas|",
    "ágil|ágeis|",
    "preciso|precisa|precisos|precisas|",
    "completo|completa|completos|completas",
);

const ABBREVIATIONS: &[&str] = &[
    "art", "arts", "inc", "par", "fl", "fls", "dr", "dra", "sr", "sra", "n", "p", "v", "ex",
];

fn antithesis_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let pattern = format!(
            concat!(
                r"(?i)(?:\bnão (?:apenas|só)\s+[^.,;\n0-9$§]{{2,45}},\s*mas também\s+[^.,;\n0-9$§]{{2,45}}(?:[;!?\n]|\.(?:\s|$)|$))",
                r"|(?:\bmais do que\s+[^.,;\n]{{2,60}},\s*trata-se de\s+[^.,;\n]{{2,60}})",
                r"|(?:\b(?:{b})\s*,\s*(?:{b})\s+e\s+(?:{b})\b)",
            ),
            b = BUZZWORDS
        );
        Regex::new(&pattern).expect("valid forced_triad regex")
    })
}

fn ends_with_abbreviation(s: &str) -> bool {
    let last_word = s.rsplit(|c: char| !c.is_alphabetic()).next().unwrap_or("");
    let lower = last_word.to_ascii_lowercase();
    ABBREVIATIONS.contains(&lower.as_str())
}

pub(super) fn collect(text: &str, max_hints: usize, out: &mut Vec<DraftLintHint>) {
    let mut cursor = SpanCursor::new();
    let mut emitted = 0;
    for m in antithesis_regex().find_iter(text) {
        if emitted >= max_hints {
            break;
        }
        let trimmed = m.as_str().trim_end_matches(['.', ';', '!', '?', '\n', '\r', ' ', '\t']);
        let byte_end = m.start() + trimmed.len();
        if ends_with_abbreviation(trimmed) && text[byte_end..].starts_with('.') {
            continue;
        }
        out.push(cursor.hint_from_bytes(text, m.start(), byte_end, RULE_FORCED_TRIAD, RULE_LABEL, EXPLANATION));
        emitted += 1;
    }
}
