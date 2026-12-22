use super::*;

/// Extracts bracketed `[kind:id]` citation tokens from `answer` and flags any token that
/// was not returned by the run's tools (`valid_refs`).
pub fn find_fabricated_citations(answer: &str, valid_refs: &[String]) -> Vec<String> {
    let mut fabricated = Vec::new();
    for canonical in cited_tokens(answer) {
        if !valid_refs.iter().any(|r| r == &canonical) && !fabricated.iter().any(|r| r == &canonical) {
            fabricated.push(canonical);
        }
    }
    fabricated.sort();
    fabricated
}

/// Every canonical `kind:id` token written inside `[...]` in `answer`.
fn cited_tokens(answer: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut rest = answer;
    while let Some(open) = rest.find('[') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find(']') else {
            break;
        };
        let raw = &rest[..close];
        rest = &rest[close + 1..];

        let candidate = match raw.rfind('[') {
            Some(inner) => &raw[inner + 1..],
            None => raw,
        };
        if let Some(canonical) = canonicalize_citation_token(candidate) {
            tokens.push(canonical);
        }
    }
    tokens
}

/// `text` without its `[kind:id]` tokens, nor the brackets left empty around one: they link an answer to its
/// sources and mean nothing in a stored record.
pub(in crate::services::agent_runtime) fn without_citation_tokens(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(close) = rest.find(']') {
        let token = rest[..close]
            .rfind('[')
            .filter(|open| canonicalize_citation_token(&rest[open + 1..close]).is_some());
        plain.push_str(match token {
            Some(open) => rest[..open].trim_end_matches(' '),
            None => &rest[..=close],
        });
        rest = &rest[close + 1..];
    }
    plain.push_str(rest);
    plain.replace(" []", "").replace(" ()", "").trim().to_string()
}

/// What a source key may start with: every kind of record the tools cite.
const PREFIXES: [&str; 21] = [
    "processo",
    "prazo",
    "publicacao",
    "financeiro",
    "documento",
    "memoria",
    "autoridade",
    "norma",
    "artigo",
    "clausula",
    "lgpd",
    "contato",
    "compromisso",
    "tarefa",
    "audiencia",
    "pericia",
    "titulo",
    "vencimento",
    "funil",
    "horas",
    "calculadora",
];

fn canonicalize_citation_token(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let (prefix_raw, id_raw) = trimmed.split_once(':')?;
    let lower = prefix_raw.trim().to_lowercase();
    // Source keys have no accents, but a model may put them back.
    let prefix = match lower.as_str() {
        "cláusula" => "clausula",
        "audiência" => "audiencia",
        "perícia" => "pericia",
        "título" => "titulo",
        "publicação" => "publicacao",
        "memória" => "memoria",
        plain => plain,
    };
    if !PREFIXES.contains(&prefix) {
        return None;
    }
    let digits = id_raw.trim();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(format!("{prefix}:{digits}"))
}

pub(super) fn extract_citations(answer: &str, available: &[ToolCitation]) -> StoredCitations {
    let mut by_key: HashMap<&str, &ToolCitation> = HashMap::new();
    for item in available {
        by_key.entry(item.ref_key.as_str()).or_insert(item);
    }

    let valid_refs: Vec<String> = by_key.keys().map(|k| (*k).to_string()).collect();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut matched = Vec::new();
    for canonical in cited_tokens(answer) {
        if let Some(item) = by_key.get(canonical.as_str())
            && seen.insert(canonical)
        {
            matched.push((*item).clone());
        }
    }
    matched.sort_by(|a, b| a.ref_key.cmp(&b.ref_key));

    let fabricated_citations = find_fabricated_citations(answer, &valid_refs);
    let has_uncited_claims =
        answer.contains("[sem fonte vinculada]") || (matched.is_empty() && !answer.trim().is_empty());

    StoredCitations {
        citations: matched,
        has_uncited_claims,
        fabricated_citations,
    }
}
