use std::sync::OnceLock;

use regex::Regex;

use super::span::hint_from_bytes;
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

fn regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let pattern = format!(
            r"(?i)(?:\bnão (?:apenas|só)\s+[^.,;\n]{{2,60}},\s*mas também\s+[^.,;\n]{{2,60}})|(?:\bmais do que\s+[^.,;\n]{{2,60}},\s*trata-se de\s+[^.,;\n]{{2,60}})|(?:\b(?:{BUZZWORDS})\s*,\s*(?:{BUZZWORDS})\s+e\s+(?:{BUZZWORDS})\b)"
        );
        Regex::new(&pattern).expect("valid forced_triad regex")
    })
}

pub(super) fn collect(text: &str, out: &mut Vec<DraftLintHint>) {
    for m in regex().find_iter(text) {
        out.push(hint_from_bytes(
            text,
            RULE_FORCED_TRIAD,
            RULE_LABEL,
            EXPLANATION,
            m.start(),
            m.end(),
        ));
    }
}
