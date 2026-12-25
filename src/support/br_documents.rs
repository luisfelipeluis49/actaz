//! CPF and CNPJ check digits (Receita Federal modulo-11 algorithm), for the Domicílio integration (#82).
//!
//! Both return the bare digits when valid. Sequences of one repeated digit pass the arithmetic but are never issued,
//! so they are refused.

/// The 11 digits of a valid CPF, masked (`000.000.000-00`) or not.
pub fn parse_cpf(input: &str) -> Option<String> {
    let digits = only_digits(input, &['.', '-', ' '])?;
    if digits.len() != 11 || is_repeated(&digits) {
        return None;
    }
    let numbers: Vec<u32> = digits.chars().filter_map(|c| c.to_digit(10)).collect();
    let first = cpf_digit(&numbers[..9]);
    let second = cpf_digit(&numbers[..10]);
    (numbers[9] == first && numbers[10] == second).then_some(digits)
}

/// The 14 characters of a valid numeric or alphanumeric CNPJ (ADR 0042, Receita Federal manual),
/// uppercased and stripped of separators (`00.000.000/0000-00` or `12.ABC.345/01DE-35`).
pub fn parse_cnpj(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed
        .chars()
        .any(|c| !c.is_ascii_alphanumeric() && !matches!(c, '.' | '-' | '/' | ' '))
    {
        return None;
    }
    let cleaned: String = trimmed
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    valid_cnpj(&cleaned).then_some(cleaned)
}

/// Validates a normalized 14-character numeric or alphanumeric CNPJ (Receita Federal modulo-11).
pub fn valid_cnpj(cnpj: &str) -> bool {
    if cnpj.len() != 14 {
        return false;
    }
    let bytes = cnpj.as_bytes();
    if !bytes[..12].iter().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
        || !bytes[12..].iter().all(u8::is_ascii_digit)
        || is_repeated(cnpj)
    {
        return false;
    }
    let (Some(first), Some(second)) = (cnpj_check_digit(&bytes[..12]), cnpj_check_digit(&bytes[..13])) else {
        return false;
    };
    bytes[12] == b'0' + first && bytes[13] == b'0' + second
}

/// `00.000.000/0000-00`.
pub fn format_cnpj(digits: &str) -> String {
    if digits.len() != 14 {
        return digits.to_string();
    }
    format!(
        "{}.{}.{}/{}-{}",
        &digits[..2],
        &digits[2..5],
        &digits[5..8],
        &digits[8..12],
        &digits[12..]
    )
}

/// `000.000.000-00`.
pub fn format_cpf(digits: &str) -> String {
    if digits.len() != 11 {
        return digits.to_string();
    }
    format!("{}.{}.{}-{}", &digits[..3], &digits[3..6], &digits[6..9], &digits[9..])
}

/// A CPF shown with only its last two digits: `***.***.***-12`.
pub fn mask_cpf(hint: &str) -> String {
    format!("***.***.***-{hint}")
}

fn only_digits(input: &str, separators: &[char]) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.chars().any(|c| !c.is_ascii_digit() && !separators.contains(&c)) {
        return None;
    }
    Some(trimmed.chars().filter(char::is_ascii_digit).collect())
}

fn is_repeated(digits: &str) -> bool {
    digits.chars().all(|c| digits.starts_with(c))
}

fn cpf_digit(numbers: &[u32]) -> u32 {
    let weight_start = numbers.len() as u32 + 1;
    let sum: u32 = numbers
        .iter()
        .enumerate()
        .map(|(i, n)| n * (weight_start - i as u32))
        .sum();
    let rest = (sum * 10) % 11;
    if rest == 10 { 0 } else { rest }
}

fn cnpj_check_digit(body: &[u8]) -> Option<u8> {
    let weights: &[i32] = match body.len() {
        12 => &[5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2],
        13 => &[6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2],
        _ => return None,
    };
    let sum = body.iter().zip(weights).try_fold(0_i32, |sum, (byte, weight)| {
        let value = match byte {
            b'0'..=b'9' | b'A'..=b'Z' => i32::from(*byte - b'0'),
            _ => return None,
        };
        sum.checked_add(value * weight)
    })?;
    let rest = sum % 11;
    Some(if rest < 2 { 0 } else { (11 - rest) as u8 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_cpf_check_digits() {
        assert_eq!(parse_cpf("529.982.247-25").as_deref(), Some("52998224725"));
        assert_eq!(parse_cpf("52998224725").as_deref(), Some("52998224725"));
        assert_eq!(parse_cpf("529.982.247-24"), None);
        assert_eq!(parse_cpf("111.111.111-11"), None);
        assert_eq!(parse_cpf("5299822472"), None);
        assert_eq!(parse_cpf("529a98224725"), None);
    }

    #[test]
    fn validates_cnpj_check_digits() {
        assert_eq!(parse_cnpj("11.222.333/0001-81").as_deref(), Some("11222333000181"));
        assert_eq!(parse_cnpj("11222333000181").as_deref(), Some("11222333000181"));
        assert_eq!(parse_cnpj("12.ABC.345/01DE-35").as_deref(), Some("12ABC34501DE35"));
        assert_eq!(parse_cnpj("12abc34501de35").as_deref(), Some("12ABC34501DE35"));
        assert_eq!(parse_cnpj("12.ABC.345/01DE-36"), None);
        assert_eq!(parse_cnpj("11.222.333/0001-80"), None);
        assert_eq!(parse_cnpj("00.000.000/0000-00"), None);
        assert_eq!(format_cnpj("11222333000181"), "11.222.333/0001-81");
        assert_eq!(format_cpf("52998224725"), "529.982.247-25");
        assert_eq!(mask_cpf("25"), "***.***.***-25");
    }
}
