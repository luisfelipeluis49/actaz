// Geographic DDDs from Anatel's Plano Geral de Códigos Nacionais.
const DDDS: &[u8] = &[
    11, 12, 13, 14, 15, 16, 17, 18, 19, 21, 22, 24, 27, 28, 31, 32, 33, 34, 35, 37, 38, 41, 42, 43, 44, 45, 46, 47, 48,
    49, 51, 53, 54, 55, 61, 62, 63, 64, 65, 66, 67, 68, 69, 71, 73, 74, 75, 77, 79, 81, 82, 83, 84, 85, 86, 87, 88, 89,
    91, 92, 93, 94, 95, 96, 97, 98, 99,
];

/// Accept domestic or country-code-prefixed Brazilian landlines and mobile numbers.
pub fn normalize_phone(input: &str) -> Option<String> {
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
    let valid_number = matches!(
        national.as_bytes().get(2..)?,
        [b'2'..=b'5', _, _, _, _, _, _, _] | [b'9', _, _, _, _, _, _, _, _]
    );

    (DDDS.contains(&ddd) && valid_number).then(|| format!("+55{national}"))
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
