//! CNJ unique case number (numeração única), Res. CNJ 65/2008.
//!
//! Art. 1º: structure `NNNNNNN-DD.AAAA.J.TR.OOOO`, 20 digits in 6 mandatory fields.
//! Art. 1º §2º: `DD` is a check digit computed with "Módulo 97 Base 10, conforme Norma ISO 7064:2003"
//! following Anexo VIII, which says the check digits are moved to the end of the number and
//! "N6 N5 N4 N3 N2 N1 N0 A3 A2 A1 A0 J2 T1 R0 O3 O2 O1 O0 D1D0 módulo 97" must equal 1.
//! Source: https://atos.cnj.jus.br/files/compilado23285720221017634de539229ab.pdf (checked 2026-12-02).

use std::fmt;

/// A CNJ number whose format and check digits passed Res. CNJ 65/2008 Anexo VIII.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CnjNumber {
    digits: [u8; 20],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CnjError {
    /// Not 20 digits in the `NNNNNNN-DD.AAAA.J.TR.OOOO` layout.
    Format,
    /// The digits are well formed but `DD` does not satisfy Anexo VIII, item VI.
    CheckDigits,
}

impl CnjNumber {
    /// Parses a masked (`NNNNNNN-DD.AAAA.J.TR.OOOO`) or unmasked (20 digits) number.
    ///
    /// Leading zeros of `NNNNNNN` must be typed: Art. 1º §1º lets courts *hide* them in their own
    /// systems, but accepting short input would make the stored number ambiguous...
    pub fn parse(input: &str) -> Result<Self, CnjError> {
        let input = input.trim();
        let raw: Vec<u8> = if input.chars().all(|c| c.is_ascii_digit()) {
            input.bytes().map(|b| b - b'0').collect()
        } else {
            masked_digits(input).ok_or(CnjError::Format)?
        };

        let digits: [u8; 20] = raw.try_into().map_err(|_| CnjError::Format)?;
        let number = Self { digits };

        if number.reordered_mod97(number.check_digits()) != 1 {
            return Err(CnjError::CheckDigits);
        }

        Ok(number)
    }

    /// Computes `DD` for the other 18 digits, per Anexo VIII items II to IV: `98 - (N A J TR O 00 mod 97)`.
    pub fn check_digits_for(sequential: &str, year: &str, segment: &str, court: &str, origin: &str) -> Option<u8> {
        let fields = [(sequential, 7), (year, 4), (segment, 1), (court, 2), (origin, 4)];
        let mut remainder = 0u32;

        for (field, len) in fields {
            if field.len() != len || !field.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            for b in field.bytes() {
                remainder = (remainder * 10 + u32::from(b - b'0')) % 97;
            }
        }

        remainder = (remainder * 100) % 97;
        Some((98 - remainder) as u8)
    }

    /// The `J` field (Art. 1º §4º): 1 STF, 2 CNJ, 3 STJ, 4 Federal, 5 Trabalho, 6 Eleitoral,
    /// 7 Militar da União, 8 Estados/DF, 9 Militar Estadual.
    pub fn segment(&self) -> u8 {
        self.digits[13]
    }

    /// The `TR` field (Art. 1º §5º): two-digit tribunal identifier within segment `J`.
    pub fn tribunal_code(&self) -> u8 {
        self.digits[14] * 10 + self.digits[15]
    }

    /// Canonical `J.TR` court identifier (e.g., `"8.26"`, `"5.02"`, `"1.00"`).
    pub fn court_code(&self) -> String {
        format!("{}.{:02}", self.segment(), self.tribunal_code())
    }

    /// The `OOOO` field (Art. 1º §6º): four-digit origin unit code.
    pub fn origin_unit(&self) -> String {
        self.digits[16..20].iter().map(|d| char::from(b'0' + d)).collect()
    }

    /// Unmasked 20-digit CNJ representation (`NNNNNNNDDAAAAJTROOOO`).
    pub fn raw_digits(&self) -> String {
        self.digits.iter().map(|d| char::from(b'0' + d)).collect()
    }

    fn check_digits(&self) -> u8 {
        self.digits[7] * 10 + self.digits[8]
    }

    fn reordered_mod97(&self, check_digits: u8) -> u32 {
        let body = self.digits[..7].iter().chain(&self.digits[9..]);
        let mut remainder = 0u32;
        for d in body {
            remainder = (remainder * 10 + u32::from(*d)) % 97;
        }
        (remainder * 100 + u32::from(check_digits)) % 97
    }
}

impl fmt::Display for CnjNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s: String = self.digits.iter().map(|d| char::from(b'0' + d)).collect();
        write!(
            f,
            "{}-{}.{}.{}.{}.{}",
            &s[0..7],
            &s[7..9],
            &s[9..13],
            &s[13..14],
            &s[14..16],
            &s[16..20]
        )
    }
}

fn masked_digits(input: &str) -> Option<Vec<u8>> {
    let (sequential, rest) = input.split_once('-')?;
    let parts: Vec<&str> = rest.split('.').collect();
    let [check, year, segment, court, origin] = parts.as_slice() else {
        return None;
    };

    let fields = [
        (sequential, 7),
        (check, 2),
        (year, 4),
        (segment, 1),
        (court, 2),
        (origin, 4),
    ];
    let mut digits = Vec::with_capacity(20);
    for (field, len) in fields {
        if field.len() != len || !field.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.extend(field.bytes().map(|b| b - b'0'));
    }

    Some(digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Vectors computed independently (Python arbitrary-precision ints) with the Res. CNJ 65/2008
    // Anexo VIII formula, DD = 98 - (NNNNNNNAAAAJTROOOO00 mod 97).
    const VALID: &[&str] = &[
        "1000123-35.2024.8.26.0100",
        "0001234-32.2023.5.02.0001",
        "5000001-34.2025.4.03.6100",
        "0000001-47.2010.1.00.0000",
        "1234567-33.2019.8.26.0053",
    ];

    #[test]
    fn accepts_valid_masked_numbers_res_cnj_65_2008_anexo_viii_item_vi() {
        for input in VALID {
            let number = CnjNumber::parse(input).unwrap_or_else(|e| panic!("{input}: {e:?}"));
            assert_eq!(number.to_string(), *input);
        }
    }

    #[test]
    fn normalizes_unmasked_digits_to_the_art_1_mask() {
        let number = CnjNumber::parse("10001233520248260100").expect("valid");
        assert_eq!(number.to_string(), "1000123-35.2024.8.26.0100");
        assert_eq!(number.segment(), 8);
    }

    #[test]
    fn trims_surrounding_whitespace() {
        assert!(CnjNumber::parse("  1000123-35.2024.8.26.0100 ").is_ok());
    }

    #[test]
    fn rejects_wrong_check_digits_anexo_viii_item_vi() {
        for input in [
            "1000123-36.2024.8.26.0100",
            "1000123-00.2024.8.26.0100",
            "0001234-23.2023.5.02.0001",
            "5000001-34.2025.4.03.6101",
            "10001233620248260100",
        ] {
            assert_eq!(CnjNumber::parse(input), Err(CnjError::CheckDigits), "{input}");
        }
    }

    #[test]
    fn rejects_malformed_layouts_art_1() {
        for input in [
            "",
            "123",
            "1000123-35.2024.8.26",
            "1000123-35.2024.8.26.01000",
            "100012-35.2024.8.26.0100",
            "1000123.35.2024.8.26.0100",
            "1000123-35.2024.826.0100",
            "1000123-3A.2024.8.26.0100",
            "1000123352024826010",
            "100012335202482601000",
        ] {
            assert_eq!(CnjNumber::parse(input), Err(CnjError::Format), "{input:?}");
        }
    }

    #[test]
    fn computes_check_digits_per_anexo_viii_items_ii_to_iv() {
        assert_eq!(
            CnjNumber::check_digits_for("1000123", "2024", "8", "26", "0100"),
            Some(35)
        );
        assert_eq!(
            CnjNumber::check_digits_for("0000001", "2010", "1", "00", "0000"),
            Some(47)
        );
        assert_eq!(CnjNumber::check_digits_for("123", "2024", "8", "26", "0100"), None);
    }

    #[test]
    fn exposes_tribunal_court_code_and_origin_unit() {
        let tjsp = CnjNumber::parse("1000123-35.2024.8.26.0100").expect("valid TJSP");
        assert_eq!(tjsp.segment(), 8);
        assert_eq!(tjsp.tribunal_code(), 26);
        assert_eq!(tjsp.court_code(), "8.26");
        assert_eq!(tjsp.origin_unit(), "0100");
        assert_eq!(tjsp.raw_digits(), "10001233520248260100");

        let trt2 = CnjNumber::parse("0001234-32.2023.5.02.0001").expect("valid TRT2");
        assert_eq!(trt2.tribunal_code(), 2);
        assert_eq!(trt2.court_code(), "5.02");
        assert_eq!(trt2.origin_unit(), "0001");
    }
}
