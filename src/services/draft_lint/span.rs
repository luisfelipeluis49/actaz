use super::DraftLintHint;

const MAX_EXCERPT_CHARS: usize = 160;

/// Builds a `DraftLintHint` from byte offsets into `text`, converting offsets to
/// Unicode scalar (`char`) indices and a 1-based line number.
pub(super) fn hint_from_bytes(
    text: &str,
    rule_id: &'static str,
    rule_label: &'static str,
    explanation: &'static str,
    byte_start: usize,
    byte_end: usize,
) -> DraftLintHint {
    let prefix = &text[..byte_start];
    let matched = &text[byte_start..byte_end];
    let start = prefix.chars().count();
    let end = start + matched.chars().count();
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;

    DraftLintHint {
        rule_id,
        rule_label,
        explanation,
        start,
        end,
        line,
        excerpt: truncate_excerpt(matched),
    }
}

fn truncate_excerpt(matched: &str) -> String {
    if matched.chars().count() <= MAX_EXCERPT_CHARS {
        return matched.to_string();
    }
    let mut out: String = matched.chars().take(MAX_EXCERPT_CHARS - 1).collect();
    out.push('…');
    out
}
