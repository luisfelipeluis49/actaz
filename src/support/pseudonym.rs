//! The pseudonym of a removed member (ADR 0019), and the text that a page shows instead of it.

/// Prefix of every pseudonym (`usuario_removido_<uuid>`). Database triggers check it.
pub const PSEUDONYM_PREFIX: &str = "usuario_removido_";

pub fn new_pseudonym() -> String {
    format!("{PSEUDONYM_PREFIX}{}", laravel::str::uuid())
}

/// "Usuário removido (3f2a)": readable, and two removed people stay apart in a history. Any other name stays as it is.
pub fn readable_name(name: &str) -> String {
    match name.strip_prefix(PSEUDONYM_PREFIX) {
        Some(code) => format!("Usuário removido ({})", code.chars().take(4).collect::<String>()),
        None => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::readable_name;

    #[test]
    fn a_page_never_shows_the_technical_pseudonym() {
        let shown = readable_name("usuario_removido_3f2a9c1e-0000-4000-8000-000000000000");
        assert_eq!(shown, "Usuário removido (3f2a)");
        assert_eq!(readable_name("Ana Prado"), "Ana Prado");
    }
}
