//! What the searches of the ERP share. The database side is `funnel_stage_name_key` (lower case, no accents); the
//! trigram indexes of migration `2026_12_25_005100` are built on it. [`search_key`] is its twin for text that the
//! database holds only as ciphertext, such as the title of a Vault document.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// A search reads no more words than this.
const MAX_WORDS: usize = 8;

/// The words typed. Every one of them must be found.
pub fn words(typed: &str) -> Vec<String> {
    typed.split_whitespace().take(MAX_WORDS).map(str::to_owned).collect()
}

/// Lower case and without accents, so that `acao` finds `Ação`.
pub fn search_key(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// The word with the wildcards of `LIKE` escaped.
pub fn like_literal(word: &str) -> String {
    word.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}

/// The digits of a word that is only a number and its punctuation, such as `4520-42.2024` or `(11)`.
pub fn digits_of(word: &str) -> Option<String> {
    let is_number = word.chars().all(|c| c.is_ascii_digit() || ".-/()+".contains(c));
    let digits: String = word.chars().filter(char::is_ascii_digit).collect();
    (is_number && !digits.is_empty()).then_some(digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_has_no_case_and_no_accents() {
        assert_eq!(search_key("Ação de COBRANÇA"), "acao de cobranca");
    }

    #[test]
    fn only_a_number_with_its_punctuation_has_digits() {
        assert_eq!(digits_of("4520-42.2024").as_deref(), Some("4520422024"));
        assert_eq!(digits_of("art5"), None);
        assert_eq!(digits_of("-"), None);
    }

    #[test]
    fn wildcards_are_read_as_text() {
        assert_eq!(like_literal(r"50%_\"), r"50\%\_\\");
    }
}
