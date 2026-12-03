//! OAB registrations (inscrições). Lei 8.906/1994 (EOAB) Art. 10: the registration is made in the
//! Conselho Seccional where the lawyer has their main domicile; §2º requires a supplementary registration
//! (inscrição suplementar) in other sections where the lawyer habitually practises.
//! There is one section per state and one for the Distrito Federal: 27 in all.

use crate::models::legal_case::BRAZILIAN_STATES;

/// The 27 OAB sections (seccionais), identified by their state code.
pub const OAB_SECTIONS: &[&str] = BRAZILIAN_STATES;

pub fn is_oab_section(state: &str) -> bool {
    OAB_SECTIONS.contains(&state)
}

/// Canonical form used for matching: digits plus an optional trailing letter, uppercase, without leading zeros.
///
/// DJEN sends `numero_oab` as text (e.g. `"123456"`). Some sections append a letter to supplementary
/// registrations... TODO(legal): confirm the official format of supplementary and intern registrations.
pub fn normalize_number(input: &str) -> Option<String> {
    let compact: String = input
        .trim()
        .chars()
        .filter(|c| !matches!(c, '.' | ' ' | '-' | '/'))
        .collect::<String>()
        .to_ascii_uppercase();

    let (digits, suffix) = match compact.char_indices().last() {
        Some((index, last)) if last.is_ascii_alphabetic() => (&compact[..index], Some(last)),
        _ => (compact.as_str(), None),
    };
    if digits.is_empty() || digits.len() > 7 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    let trimmed = digits.trim_start_matches('0');
    if trimmed.is_empty() {
        return None;
    }

    Some(match suffix {
        Some(letter) => format!("{trimmed}{letter}"),
        None => trimmed.to_string(),
    })
}

/// Canonical state code (uppercase), when it is one of the 27 sections.
pub fn normalize_section(input: &str) -> Option<String> {
    let state = input.trim().to_ascii_uppercase();
    is_oab_section(&state).then_some(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_27_sections_one_per_state_and_the_federal_district() {
        assert_eq!(OAB_SECTIONS.len(), 27);
        assert!(is_oab_section("DF"));
        assert!(is_oab_section("SP"));
        assert!(!is_oab_section("XX"));
        assert!(!is_oab_section("sp"));
    }

    #[test]
    fn normalizes_numbers_for_matching() {
        assert_eq!(normalize_number("123456").as_deref(), Some("123456"));
        assert_eq!(normalize_number(" 012.345 ").as_deref(), Some("12345"));
        assert_eq!(normalize_number("12345a").as_deref(), Some("12345A"));
        assert_eq!(normalize_number(""), None);
        assert_eq!(normalize_number("000"), None);
        assert_eq!(normalize_number("12a45"), None);
        assert_eq!(normalize_number("12345678"), None);
    }

    #[test]
    fn normalizes_sections() {
        assert_eq!(normalize_section(" sp ").as_deref(), Some("SP"));
        assert_eq!(normalize_section("ZZ"), None);
    }
}
