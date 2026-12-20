//! Deterministic pt-BR AI-writing checklist linter for agent drafts (#219).
//!
//! Strictly read-only: inspects an immutable `&str` and returns structured review
//! hints (`DraftLintHint`) so the lawyer remains the author. Never rewrites or
//! mutates draft text.
//!
//! Offset convention: `start` and `end` are **Unicode scalar (`char`) offsets**
//! (`start` inclusive, `end` exclusive), and `line` is a **1-based line number**.

mod chatbot_residue;
mod decorative_markdown;
mod filler_disclaimer;
mod forced_triad;
mod repeated_reexplaining;
mod span;

use serde::{Deserialize, Serialize};

pub const MAX_LINT_BYTES: usize = 100_000;

pub const RULE_CHATBOT_RESIDUE: &str = "chatbot_residue";
pub const RULE_FILLER_DISCLAIMER: &str = "filler_disclaimer";
pub const RULE_DECORATIVE_MARKDOWN: &str = "decorative_markdown";
pub const RULE_FORCED_TRIAD: &str = "forced_triad";
pub const RULE_REPEATED_REEXPLAINING: &str = "repeated_reexplaining";

/// A single read-only review hint pointing at a span in a pt-BR draft.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DraftLintHint {
    pub rule_id: &'static str,
    pub rule_label: &'static str,
    pub explanation: &'static str,
    /// Inclusive Unicode scalar (`char`) offset in the inspected text.
    pub start: usize,
    /// Exclusive Unicode scalar (`char`) offset in the inspected text.
    pub end: usize,
    /// 1-based line number where the matched span begins.
    pub line: usize,
    /// Exact matched substring (never rewritten; truncated safely only if > 160 chars).
    pub excerpt: String,
}

/// Configuration controlling which checklist rules run and their thresholds.
/// Threshold semantics: `max_bold_spans_before_flag` emits all spans once met; `max_reexplain_markers_before_flag` emits from the threshold-th occurrence onward.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DraftLintConfig {
    pub chatbot_residue: bool,
    pub filler_disclaimer: bool,
    pub decorative_markdown: bool,
    pub forced_triad: bool,
    pub repeated_reexplaining: bool,
    pub max_bold_spans_before_flag: usize,
    pub max_reexplain_markers_before_flag: usize,
    pub max_hints: usize,
}

impl Default for DraftLintConfig {
    fn default() -> Self {
        Self {
            chatbot_residue: true,
            filler_disclaimer: true,
            decorative_markdown: true,
            forced_triad: true,
            repeated_reexplaining: true,
            max_bold_spans_before_flag: 4,
            max_reexplain_markers_before_flag: 2,
            max_hints: 30,
        }
    }
}

impl DraftLintConfig {
    /// Returns the default config with each named rule ID disabled.
    pub fn with_disabled_rules(disabled: &[&str]) -> Self {
        let mut config = Self::default();
        for &rule in disabled {
            match rule {
                RULE_CHATBOT_RESIDUE => config.chatbot_residue = false,
                RULE_FILLER_DISCLAIMER => config.filler_disclaimer = false,
                RULE_DECORATIVE_MARKDOWN => config.decorative_markdown = false,
                RULE_FORCED_TRIAD => config.forced_triad = false,
                RULE_REPEATED_REEXPLAINING => config.repeated_reexplaining = false,
                _ => {}
            }
        }
        config
    }
}

fn floor_char_boundary(text: &str, max_bytes: usize) -> usize {
    let mut end = max_bytes.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// Inspects a pt-BR draft for common AI-writing tells and returns deterministic,
/// sorted review hints capped at `config.max_hints`.
pub fn lint_pt_br(text: &str, config: &DraftLintConfig) -> Vec<DraftLintHint> {
    if text.is_empty() || config.max_hints == 0 {
        return Vec::new();
    }

    let bounded = &text[..floor_char_boundary(text, MAX_LINT_BYTES)];
    let mut hints = Vec::new();
    if config.chatbot_residue {
        chatbot_residue::collect(bounded, config.max_hints, &mut hints);
    }
    if config.filler_disclaimer {
        filler_disclaimer::collect(bounded, config.max_hints, &mut hints);
    }
    if config.decorative_markdown {
        decorative_markdown::collect(bounded, config.max_bold_spans_before_flag, config.max_hints, &mut hints);
    }
    if config.forced_triad {
        forced_triad::collect(bounded, config.max_hints, &mut hints);
    }
    if config.repeated_reexplaining {
        repeated_reexplaining::collect(
            bounded,
            config.max_reexplain_markers_before_flag,
            config.max_hints,
            &mut hints,
        );
    }

    hints.sort_by(|a, b| (a.start, a.end, a.rule_id).cmp(&(b.start, b.end, b.rule_id)));
    hints.truncate(config.max_hints);
    hints
}
