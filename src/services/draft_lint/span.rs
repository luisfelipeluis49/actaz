use super::DraftLintHint;

const MAX_EXCERPT_CHARS: usize = 160;

/// Single-pass cursor that maps ascending byte offsets into Unicode scalar (`char`)
/// offsets and 1-based line numbers in `O(N)` total time per pass.
pub(super) struct SpanCursor {
    last_byte: usize,
    char_count: usize,
    line_num: usize,
}

impl SpanCursor {
    pub(super) fn new() -> Self {
        Self {
            last_byte: 0,
            char_count: 0,
            line_num: 1,
        }
    }

    pub(super) fn hint_from_bytes(
        &mut self,
        text: &str,
        byte_start: usize,
        byte_end: usize,
        rule_id: &'static str,
        rule_label: &'static str,
        explanation: &'static str,
    ) -> DraftLintHint {
        assert!(
            byte_start >= self.last_byte,
            "SpanCursor requires ascending byte_start ({byte_start} < {})",
            self.last_byte
        );
        let delta = &text[self.last_byte..byte_start];
        self.char_count += delta.chars().count();
        self.line_num += delta.bytes().filter(|&b| b == b'\n').count();
        self.last_byte = byte_start;

        let matched = &text[byte_start..byte_end];
        let start = self.char_count;
        let end = start + matched.chars().count();

        DraftLintHint {
            rule_id,
            rule_label,
            explanation,
            start,
            end,
            line: self.line_num,
            excerpt: truncate_excerpt(matched),
        }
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
