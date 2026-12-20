use std::sync::OnceLock;

use regex::Regex;

use super::span::SpanCursor;
use super::{DraftLintHint, RULE_FILLER_DISCLAIMER};

const RULE_LABEL: &str = "Frase de preenchimento ou ressalva genérica";
const EXPLANATION: &str = "Expressão genérica típica de texto gerado por IA ou ressalva padronizada. Substitua por fundamentação jurídica direta e objetiva.";

const PATTERN: &str = concat!(
    r"(?i)",
    r"(?:\b(?:vale ressaltar que|é importante destacar que|é fundamental observar que|é essencial notar que|cabe salientar que|cumpre destacar,\s*de modo geral,\s*que)\b)",
    r"|(?:\b(?:em última análise|no cenário atual|diante desse contexto complexo),)",
    r"|(?:\beste texto tem caráter meramente informativo(?:\s+e\s+não\s+substitui\s+(?:a\s+)?consulta\s+a\s+um\s+advogado)?\b)",
    r"|(?:\besta resposta tem caráter meramente informativo(?:\s+e\s+não\s+substitui\s+(?:a\s+)?orientação\s+jurídica)?\b)",
    r"|(?:\bnão substitui\s+(?:a\s+)?consulta\s+a\s+um\s+advogado\b)",
    r"|(?:\bconsulte sempre um advogado especializado\b)",
);

fn regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(PATTERN).expect("valid filler_disclaimer regex"))
}

pub(super) fn collect(text: &str, max_hints: usize, out: &mut Vec<DraftLintHint>) {
    let mut cursor = SpanCursor::new();
    for m in regex().find_iter(text).take(max_hints) {
        out.push(cursor.hint_from_bytes(
            text,
            m.start(),
            m.end(),
            RULE_FILLER_DISCLAIMER,
            RULE_LABEL,
            EXPLANATION,
        ));
    }
}
