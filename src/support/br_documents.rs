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

/// The 14 digits of a valid CNPJ, masked (`00.000.000/0000-00`) or not.
pub fn parse_cnpj(input: &str) -> Option<String> {
    let digits = only_digits(input, &['.', '-', '/', ' '])?;
    if digits.len() != 14 || is_repeated(&digits) {
        return None;
    }
    let numbers: Vec<u32> = digits.chars().filter_map(|c| c.to_digit(10)).collect();
    let first = cnpj_digit(&numbers[..12]);
    let second = cnpj_digit(&numbers[..13]);
    (numbers[12] == first && numbers[13] == second).then_some(digits)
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
    digits.chars().all(|c| Some(c) == digits.chars().next())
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

fn cnpj_digit(numbers: &[u32]) -> u32 {
    let weights: &[u32] = if numbers.len() == 12 {
        &[5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]
    } else {
        &[6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]
    };
    let sum: u32 = numbers.iter().zip(weights).map(|(n, w)| n * w).sum();
    let rest = sum % 11;
    if rest < 2 { 0 } else { 11 - rest }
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
        assert_eq!(parse_cnpj("11.222.333/0001-80"), None);
        assert_eq!(parse_cnpj("00.000.000/0000-00"), None);
        assert_eq!(format_cnpj("11222333000181"), "11.222.333/0001-81");
        assert_eq!(mask_cpf("25"), "***.***.***-25");
    }
}
