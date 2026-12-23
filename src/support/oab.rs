//! OAB registrations (inscrições). Lei 8.906/1994 (EOAB) Art. 10: the registration is made in the
//! Conselho Seccional where the lawyer has their main domicile; §2º requires a supplementary registration
//! (inscrição suplementar) in other sections where the lawyer habitually practises.
//! There is one section per state and one for the Distrito Federal: 27 in all.

/// Federative units (UF).
pub const BRAZILIAN_STATES: &[&str] = &[
    "AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB", "PR", "PE", "PI", "RJ",
    "RN", "RS", "RO", "RR", "SC", "SP", "SE", "TO",
];

/// The 27 OAB sections (seccionais), identified by their state code.
pub const OAB_SECTIONS: &[&str] = BRAZILIAN_STATES;

pub fn is_oab_section(state: &str) -> bool {
    OAB_SECTIONS.contains(&state)
}

/// Canonical form used for matching: digits plus an optional trailing letter, uppercase, without leading zeros.
///
/// DJEN sends `numero_oab` as text. Formats seen in the live API:
/// - spike 0007 / #27: zero-padded digits with a lowercase state (`"0999001"`, `"sp"`);
/// - live check of 03/12/2026 (#81 B11; 24 communications, 892 lawyer entries for one SP query): plain digits of 3 to
///   6 places, uppercase states, and one supplementary-style registration with a trailing letter (`99999B`).
///
/// The suffix is significant: querying `numeroOab` with the letter returned that registration's 16 communications,
/// the same digits without it returned 1 other one, and a lowercase letter matched like an uppercase one. So the
/// canonical form keeps one trailing letter, uppercased, and the import queries with it.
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

    /// #81 B11, live DJEN check of 03/12/2026: a registration with a letter suffix is a different registration
    /// from the bare digits, and DJEN matches the letter case-insensitively.
    #[test]
    fn keeps_the_registration_suffix_seen_in_djen() {
        assert_eq!(normalize_number("99999B").as_deref(), Some("99999B"));
        assert_eq!(normalize_number("99999b").as_deref(), Some("99999B"));
        assert_ne!(normalize_number("99999B"), normalize_number("99999"));
        assert_eq!(
            normalize_number("0999001").as_deref(),
            normalize_number("999001").as_deref()
        );
        assert_eq!(normalize_section("SP").as_deref(), Some("SP"));
        assert_eq!(normalize_section("sp").as_deref(), Some("SP"));
    }

    /// #107, #81 B11: the formats evidenced in the live sample recorded for #27 (spike 0007), and the separators
    /// and trailing letter the normaliser accepts. Both sides of a match go through the same function.
    #[test]
    fn normalizes_the_formats_seen_in_the_djen_sample() {
        // Recorded shape: zero-padded to seven digits, state in lowercase.
        assert_eq!(normalize_number("0999001").as_deref(), Some("999001"));
        assert_eq!(normalize_section("sp").as_deref(), Some("SP"));
        // What a member types in the OAB registration form matches the DJEN value.
        assert_eq!(normalize_number("999.001"), normalize_number("0999001"));
        assert_eq!(normalize_number("999001"), normalize_number("0999001"));
        // One trailing letter (supplementary registrations in some sections), any case, any separator.
        assert_eq!(normalize_number("0012345a").as_deref(), Some("12345A"));
        assert_eq!(normalize_number("12.345-A").as_deref(), Some("12345A"));
        assert_eq!(normalize_number("12345/A").as_deref(), Some("12345A"));
        // Anything else is not a registration number.
        assert_eq!(normalize_number("A12345"), None);
        assert_eq!(normalize_number("12345AB"), None);
        assert_eq!(normalize_number("SP 12345"), None);
    }

    #[test]
    fn normalizes_sections() {
        assert_eq!(normalize_section(" sp ").as_deref(), Some("SP"));
        assert_eq!(normalize_section("ZZ"), None);
    }
}
