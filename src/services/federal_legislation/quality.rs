//! Import text-quality & OCR-error validator (#216, ADR 0081).
//!
//! Catches Unicode replacement characters, UTF-8/Latin-1 mojibake, disallowed ASCII control
//! characters, broken OCR line-break hyphenation, isolated single-letter OCR noise, and
//! suspiciously truncated or empty article bodies before persistence.

use std::fmt;

/// Minimum character length for an article's `caput` body.
pub const MIN_CAPUT_CHARS: usize = 8;

/// Common UTF-8 decoded as Latin-1/Windows-1252 mojibake sequences in Portuguese legal text.
const MOJIBAKE_SEQUENCES: [&str; 21] = [
    "Ã§",
    "Ã£",
    "Ã©",
    "Ã³",
    "Ã¡",
    "Ã\u{00AD}",
    "Ãº",
    "Â§",
    "Âº",
    "Âª",
    "Ãª",
    "Ã´",
    "Ãµ",
    "Ã¢",
    "Ã ",
    "Ã‡",
    "Ãƒ",
    "Ã‰",
    "Ã“",
    "Ã\u{0081}",
    "Ãš",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextQualityIssue {
    ReplacementChar {
        field: &'static str,
    },
    Mojibake {
        field: &'static str,
        sequence: &'static str,
    },
    ControlChar {
        field: &'static str,
        codepoint: u32,
    },
    BrokenHyphenation {
        field: &'static str,
    },
    IsolatedLetterNoise {
        field: &'static str,
    },
    EmptyOrTruncated {
        field: &'static str,
        min_chars: usize,
    },
}

impl fmt::Display for TextQualityIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReplacementChar { field } => {
                write!(f, "campo '{field}' contém caractere de substituição Unicode (U+FFFD)")
            }
            Self::Mojibake { field, sequence } => {
                write!(f, "campo '{field}' contém sequência de mojibake ('{sequence}')")
            }
            Self::ControlChar { field, codepoint } => {
                write!(
                    f,
                    "campo '{field}' contém caractere de controle inválido (0x{codepoint:02X})"
                )
            }
            Self::BrokenHyphenation { field } => {
                write!(f, "campo '{field}' contém hifenização quebrada típica de OCR ('-\\n')")
            }
            Self::IsolatedLetterNoise { field } => {
                write!(
                    f,
                    "campo '{field}' contém ruído excessivo de letras isoladas típico de OCR"
                )
            }
            Self::EmptyOrTruncated { field, min_chars } => {
                write!(
                    f,
                    "campo '{field}' está vazio ou truncado (mínimo {min_chars} caracteres)"
                )
            }
        }
    }
}

impl std::error::Error for TextQualityIssue {}

/// Validates general text quality for norm metadata or article text fields.
pub fn validate_text_quality(field: &'static str, text: &str) -> Result<(), TextQualityIssue> {
    if text.contains('\u{FFFD}') {
        return Err(TextQualityIssue::ReplacementChar { field });
    }
    if let Some(seq) = find_mojibake(text) {
        return Err(TextQualityIssue::Mojibake { field, sequence: seq });
    }
    if let Some(code) = find_disallowed_control_char(text) {
        return Err(TextQualityIssue::ControlChar { field, codepoint: code });
    }
    if has_broken_hyphenation(text) {
        return Err(TextQualityIssue::BrokenHyphenation { field });
    }
    if has_isolated_letter_ocr_noise(text) {
        return Err(TextQualityIssue::IsolatedLetterNoise { field });
    }
    Ok(())
}

/// Validates an article's `caput` and `full_text` for emptiness/truncation and OCR/encoding artifacts.
pub fn validate_article_text_quality(caput: &str, full_text: &str) -> Result<(), TextQualityIssue> {
    let trimmed_caput = caput.trim();
    if trimmed_caput.chars().count() < MIN_CAPUT_CHARS {
        return Err(TextQualityIssue::EmptyOrTruncated {
            field: "caput",
            min_chars: MIN_CAPUT_CHARS,
        });
    }
    let trimmed_full = full_text.trim();
    if trimmed_full.chars().count() < MIN_CAPUT_CHARS {
        return Err(TextQualityIssue::EmptyOrTruncated {
            field: "full_text",
            min_chars: MIN_CAPUT_CHARS,
        });
    }
    validate_text_quality("caput", trimmed_caput)?;
    validate_text_quality("full_text", trimmed_full)?;
    Ok(())
}

fn find_mojibake(text: &str) -> Option<&'static str> {
    MOJIBAKE_SEQUENCES.into_iter().find(|seq| text.contains(seq))
}

fn find_disallowed_control_char(text: &str) -> Option<u32> {
    for ch in text.chars() {
        if ch.is_control() && !matches!(ch, '\n' | '\r' | '\t') {
            return Some(ch as u32);
        }
    }
    None
}

/// Detects mid-word OCR line breaks such as `"pro-\ncesso"` or `"pro-\r\ncesso"`.
fn has_broken_hyphenation(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    for idx in 1..chars.len().saturating_sub(1) {
        if chars[idx] != '-' || !chars[idx - 1].is_alphabetic() {
            continue;
        }
        let next_idx = if chars[idx + 1] == '\n' {
            idx + 2
        } else if chars[idx + 1] == '\r' && chars.get(idx + 2) == Some(&'\n') {
            idx + 3
        } else {
            continue;
        };
        if chars.get(next_idx).is_some_and(|c| c.is_alphabetic()) {
            return true;
        }
    }
    false
}

/// Detects runs of 4 or more consecutive isolated single-letter tokens (e.g. `"a r t i g o"`).
fn has_isolated_letter_ocr_noise(text: &str) -> bool {
    let mut consecutive = 0usize;
    for token in text.split_whitespace() {
        let mut chars = token.chars();
        let is_single_letter = matches!((chars.next(), chars.next()), (Some(c), None) if c.is_alphabetic());
        if is_single_letter {
            consecutive += 1;
            if consecutive >= 4 {
                return true;
            }
        } else {
            consecutive = 0;
        }
    }
    false
}
