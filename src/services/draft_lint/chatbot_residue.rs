use std::sync::OnceLock;

use regex::Regex;

use super::span::SpanCursor;
use super::{DraftLintHint, RULE_CHATBOT_RESIDUE};

const RULE_LABEL: &str = "Resíduo conversacional de chatbot";
const EXPLANATION: &str = "Trecho com tom conversacional de assistente de IA. Remova saudações, confirmações ou encerramentos de chat antes de usar em peça ou parecer jurídico.";

const PATTERN: &str = concat!(
    r"(?im)",
    r"(?:^[ \t]*(?:claro|com certeza|perfeito|ótimo|sem problemas)[ \t]*!)",
    r"|(?:^[ \t]*(?:claro|com certeza),?[ \t]+(?:aqui está|segue|posso|vou|com prazer|vamos)\b)",
    r"|(?:\b(?:aqui está o rascunho|aqui está a minuta|aqui está uma minuta|aqui está o texto solicitado|segue abaixo o texto solicitado|segue abaixo o rascunho|segue o rascunho solicitado|como assistente de ia|como um modelo de linguagem|como modelo de linguagem|como inteligência artificial|posso ajudar com|fico à disposição para ajustar|fico à disposição para revisar)\b)",
    r"|(?:\b(?:espero que isso ajude|espero ter ajudado|se precisar de mais alguma coisa|se precisar de qualquer ajuste|caso queira que eu ajuste|caso deseje que eu altere|me avise se desejar|avise-me se quiser|estou à disposição para (?:ajustar|revisar|ajudar))\b)",
);

fn regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(PATTERN).expect("valid chatbot_residue regex"))
}

pub(super) fn collect(text: &str, max_hints: usize, out: &mut Vec<DraftLintHint>) {
    let mut cursor = SpanCursor::new();
    for m in regex().find_iter(text).take(max_hints) {
        let trimmed = m.as_str().trim_start_matches([' ', '\t']);
        let offset = m.as_str().len() - trimmed.len();
        out.push(cursor.hint_from_bytes(
            text,
            m.start() + offset,
            m.end(),
            RULE_CHATBOT_RESIDUE,
            RULE_LABEL,
            EXPLANATION,
        ));
    }
}
