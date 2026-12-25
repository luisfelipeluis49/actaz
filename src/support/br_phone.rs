// Geographic DDDs from Anatel's Plano Geral de Códigos Nacionais.
const DDDS: &[u8] = &[
    11, 12, 13, 14, 15, 16, 17, 18, 19, 21, 22, 24, 27, 28, 31, 32, 33, 34, 35, 37, 38, 41, 42, 43, 44, 45, 46, 47, 48,
    49, 51, 53, 54, 55, 61, 62, 63, 64, 65, 66, 67, 68, 69, 71, 73, 74, 75, 77, 79, 81, 82, 83, 84, 85, 86, 87, 88, 89,
    91, 92, 93, 94, 95, 96, 97, 98, 99,
];

/// Accept domestic or country-code-prefixed Brazilian landlines and mobile numbers, as people type them. A number that
/// always has its country code, like the ones Meta sends, goes through [`international`] first.
pub fn normalize_phone(input: &str) -> Option<String> {
    let national = national_digits(input)?;
    let valid_number = matches!(
        national.as_bytes().get(2..)?,
        [b'2'..=b'5', _, _, _, _, _, _, _] | [b'9', _, _, _, _, _, _, _, _]
    );
    valid_number.then(|| format!("+55{national}"))
}

/// One form for a mobile number written with and without the ninth digit, `553177770011` and `(31) 97777-0011`. Only to
/// compare numbers: Meta still names many Brazilian accounts without the digit, and a message goes to the number as Meta
/// sent it. A landline starts with 2 to 5 and keeps its eight digits.
pub fn comparable_phone(input: &str) -> Option<String> {
    normalize_phone(input).or_else(|| {
        let national = national_digits(input)?;
        let (ddd, number) = national.split_at(2);
        let is_old_mobile = number.len() == 8 && matches!(number.as_bytes()[0], b'6'..=b'9');
        is_old_mobile.then(|| format!("+55{ddd}9{number}"))
    })
}

/// A number that always has its country code but may come without the `+`, `6591234567` from Singapore, in the form that
/// nobody reads as a Brazilian number: only `+55…` is one (#519). `None` without digits.
pub fn international(input: &str) -> Option<String> {
    let digits: String = input.chars().filter(char::is_ascii_digit).collect();
    (!digits.is_empty()).then(|| format!("+{digits}"))
}

/// The area code and the number, without the country code; `None` for anything that is no Brazilian number.
fn national_digits(input: &str) -> Option<String> {
    let input = input.trim();
    let international = input.starts_with('+');
    let input = input.strip_prefix('+').unwrap_or(input);
    if !input
        .bytes()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b' ' | b'(' | b')' | b'-'))
    {
        return None;
    }

    let digits: String = input.chars().filter(char::is_ascii_digit).collect();
    let national = if international || digits.len() > 11 {
        digits.strip_prefix("55")?
    } else {
        &digits
    };
    let ddd = national.get(..2)?.parse::<u8>().ok()?;
    DDDS.contains(&ddd).then(|| national.to_owned())
}

/// The national form for readers, `(11) 91234-5678`, of a number from [`normalize_phone`].
pub fn display_phone(normalized: &str) -> String {
    let national = normalized.strip_prefix("+55").unwrap_or(normalized);
    if !national.is_ascii() || national.len() < 10 {
        return normalized.to_owned();
    }
    let (ddd, number) = national.split_at(2);
    let (prefix, suffix) = number.split_at(number.len() - 4);
    format!("({ddd}) {prefix}-{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_67_geographic_ddds_and_rejects_unassigned_codes() {
        assert_eq!(DDDS.len(), 67);
        assert!(DDDS.windows(2).all(|pair| pair[0] < pair[1]));
        for ddd in 0..=99 {
            assert_eq!(
                normalize_phone(&format!("{ddd:02}99987-6543")).is_some(),
                DDDS.contains(&ddd),
                "DDD {ddd:02}",
            );
        }
    }

    #[test]
    fn shows_landlines_and_mobile_numbers_in_the_national_form() {
        assert_eq!(display_phone("+5511999876543"), "(11) 99987-6543");
        assert_eq!(display_phone("+555532345678"), "(55) 3234-5678");
        assert_eq!(display_phone("190"), "190");
    }

    #[test]
    fn compares_a_mobile_number_with_and_without_the_ninth_digit() {
        for input in [
            "553177770011",
            "+55 31 7777-0011",
            "(31) 7777-0011",
            "(31) 97777-0011",
            "5531977770011",
        ] {
            assert_eq!(comparable_phone(input).as_deref(), Some("+5531977770011"), "{input}");
        }
        assert_eq!(comparable_phone("(31) 6123-4567").as_deref(), Some("+5531961234567"));
        for landline in ["(31) 2345-6789", "553132345678", "(31) 5234-5678"] {
            let form = comparable_phone(landline).unwrap();
            assert_eq!((form.len(), Some(form)), (13, normalize_phone(landline)), "{landline}");
        }
        for invalid in [
            "",
            "55",
            "3177770",
            "(31) 1777-0011",
            "+1 415 777 0011",
            "317777001",
            "(20) 7777-0011",
        ] {
            assert_eq!(comparable_phone(invalid), None, "{invalid}");
        }
        // The form of a stored number does not change: only the comparison knows the old one.
        assert_eq!(normalize_phone("(31) 7777-0011"), None);
    }

    #[test]
    fn a_number_with_country_code_is_brazilian_only_with_55() {
        // Singapore, Norway and Denmark: typed without a `+`, each one reads as a Brazilian number.
        for foreign in ["6591234567", "4791234567", "4561234567", "4520123456", "+65 9123 4567"] {
            let form = international(foreign).unwrap();
            assert_eq!(
                (normalize_phone(&form), comparable_phone(&form)),
                (None, None),
                "{foreign}"
            );
        }
        assert!(comparable_phone("6591234567").is_some() && normalize_phone("4520123456").is_some());
        for (brazilian, expected) in [
            ("553177770011", "+5531977770011"),
            ("5531977770011", "+5531977770011"),
            ("+5531977770011", "+5531977770011"),
            ("555591234567", "+5555991234567"),
            ("553132345678", "+553132345678"),
        ] {
            let form = international(brazilian).unwrap();
            assert_eq!(comparable_phone(&form).as_deref(), Some(expected), "{brazilian}");
        }
        assert_eq!((international(""), international("+")), (None, None));
    }

    #[test]
    fn normalizes_domestic_and_international_numbers() {
        for input in ["(55) 3234-5678", "55 55 3234-5678", "+55 (55) 3234-5678"] {
            assert_eq!(normalize_phone(input).as_deref(), Some("+555532345678"));
        }
        assert_eq!(normalize_phone("11999876543").as_deref(), Some("+5511999876543"));
        for invalid in ["+1 415 555 0123", "+55 11 0000-0000", "11 89987-6543", "11999876543 x1"] {
            assert_eq!(normalize_phone(invalid), None);
        }
    }
}
