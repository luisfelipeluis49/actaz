//! The five kinds of PIX key, written as the Central Bank stores them (DICT).
use super::br_documents::{format_cnpj, format_cpf, parse_cnpj, parse_cpf};
use super::br_phone::{display_phone, normalize_phone};

/// The longest e-mail that can be a key.
const MAX_EMAIL: usize = 77;

/// A key as it is stored, or `None` for a text that is none. Eleven digits are a CPF: a phone needs `+55` or its
/// parentheses, so that one is never taken for the other.
pub fn parse_pix_key(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.contains('@') {
        return email(typed);
    }
    if typed.starts_with('+') || typed.contains('(') {
        return normalize_phone(typed);
    }
    random(typed).or_else(|| parse_cpf(typed)).or_else(|| parse_cnpj(typed))
}

/// What the key is, for a person who reads it.
pub fn pix_key_kind(key: &str) -> &'static str {
    match key {
        key if key.contains('@') => "e-mail",
        key if key.starts_with('+') => "telefone",
        key if key.len() == 11 => "CPF",
        key if key.len() == 14 => "CNPJ",
        _ => "chave aleatória",
    }
}

/// The key as people write it.
pub fn display_pix_key(key: &str) -> String {
    match pix_key_kind(key) {
        "telefone" => display_phone(key),
        "CPF" => format_cpf(key),
        "CNPJ" => format_cnpj(key),
        _ => key.to_owned(),
    }
}

fn email(typed: &str) -> Option<String> {
    let (user, domain) = typed.split_once('@')?;
    let plain = |part: &str| !part.is_empty() && !part.contains(['@', ' ']) && part.is_ascii();
    let valid = plain(user) && plain(domain) && domain.contains('.') && !domain.starts_with('.');
    (valid && !domain.ends_with('.') && typed.len() <= MAX_EMAIL).then(|| typed.to_lowercase())
}

/// 32 hexadecimal digits in five groups.
fn random(typed: &str) -> Option<String> {
    let groups: Vec<&str> = typed.split('-').collect();
    let hex = |group: &&str| group.bytes().all(|byte| byte.is_ascii_hexdigit());
    let sizes = groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12]);
    (sizes && groups.iter().all(hex)).then(|| typed.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_key_is_read_and_named() {
        for (typed, stored, kind) in [
            ("529.982.247-25", "52998224725", "CPF"),
            ("11.222.333/0001-81", "11222333000181", "CNPJ"),
            ("(11) 91234-5678", "+5511912345678", "telefone"),
            ("+55 11 91234-5678", "+5511912345678", "telefone"),
            (" Financeiro@Exemplo.adv.br ", "financeiro@exemplo.adv.br", "e-mail"),
            (
                "123E4567-e89b-12d3-a456-426655440000",
                "123e4567-e89b-12d3-a456-426655440000",
                "chave aleatória",
            ),
        ] {
            let key = parse_pix_key(typed);
            assert_eq!(key.as_deref(), Some(stored), "{typed}");
            assert_eq!(pix_key_kind(stored), kind);
        }
        assert_eq!(display_pix_key("+5511912345678"), "(11) 91234-5678");
        assert_eq!(display_pix_key("52998224725"), "529.982.247-25");
    }

    #[test]
    fn a_text_that_is_no_key_is_refused() {
        for wrong in [
            "",
            "11912345678",
            "529.982.247-26",
            "financeiro@",
            "a b@exemplo.com",
            "x@y@exemplo.com",
            "123e4567-e89b-12d3-a456-42665544000g",
            "minha chave",
        ] {
            assert_eq!(parse_pix_key(wrong), None, "{wrong}");
        }
    }
}
