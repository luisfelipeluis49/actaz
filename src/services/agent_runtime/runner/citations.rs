use super::*;

/// Extracts bracketed `[kind:id]` citation tokens from `answer` and flags any token that
/// was not returned by the run's tools (`valid_refs`).
pub fn find_fabricated_citations(answer: &str, valid_refs: &[String]) -> Vec<String> {
    const PREFIXES: [&str; 7] = [
        "processo:",
        "prazo:",
        "publicacao:",
        "financeiro:",
        "documento:",
        "memoria:",
        "autoridade:",
    ];

    let mut fabricated = Vec::new();
    let mut rest = answer;
    while let Some(open) = rest.find('[') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find(']') else {
            break;
        };
        let candidate = &rest[..close];
        rest = &rest[close + 1..];

        if let Some(id_part) = PREFIXES.iter().find_map(|prefix| candidate.strip_prefix(prefix))
            && !id_part.is_empty()
            && id_part.bytes().all(|b| b.is_ascii_digit())
            && !valid_refs.iter().any(|r| r == candidate)
            && !fabricated.iter().any(|r| r == candidate)
        {
            fabricated.push(candidate.to_string());
        }
    }
    fabricated.sort();
    fabricated
}

pub(super) fn extract_citations(answer: &str, available: &[ToolCitation]) -> StoredCitations {
    let mut by_key: HashMap<&str, &ToolCitation> = HashMap::new();
    for item in available {
        by_key.entry(item.ref_key.as_str()).or_insert(item);
    }

    let mut matched = Vec::new();
    let mut valid_refs = Vec::with_capacity(by_key.len());
    for (key, item) in by_key {
        valid_refs.push(key.to_string());
        if answer.contains(&format!("[{key}]")) {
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
