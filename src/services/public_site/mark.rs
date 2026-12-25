//! The mark of a firm that has uploaded no logo: its initials, in the colours of its theme.

use crate::services::site_theme::ThemeColors;

/// Words of a firm's name that say nothing about which firm it is.
const FILLER_WORDS: [&str; 15] = [
    "a",
    "e",
    "o",
    "da",
    "de",
    "do",
    "das",
    "dos",
    "advocacia",
    "advogada",
    "advogadas",
    "advogado",
    "advogados",
    "associados",
    "sociedade",
];

/// Up to two capital letters: `Silva & Souza Advogados` gives `SS`.
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let telling = words
        .iter()
        .filter(|word| !FILLER_WORDS.contains(&word.to_lowercase().as_str()));
    let letters = first_letters(telling);
    if letters.is_empty() {
        first_letters(words.iter())
    } else {
        letters
    }
}

fn first_letters<'a>(words: impl Iterator<Item = &'a &'a str>) -> String {
    words
        .filter_map(|word| word.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

/// The icon of the browser tab. `initials` holds letters and digits only, and the colours are checked hex values, so
/// nothing needs escaping.
pub fn icon_svg(initials: &str, colors: &ThemeColors) -> String {
    let size = if initials.chars().count() > 1 { 30 } else { 38 };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\"><rect width=\"64\" height=\"64\" rx=\"10\" \
         fill=\"{}\"/><text x=\"32\" y=\"32\" dy=\".36em\" text-anchor=\"middle\" font-family=\"Georgia, serif\" \
         font-size=\"{size}\" fill=\"#ffffff\">{initials}</text></svg>",
        colors.primary
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_come_from_the_telling_words_of_the_name() {
        for (name, expected) in [
            ("Silva & Souza Advogados", "SS"),
            ("Advocacia Ávila", "Á"),
            ("Sociedade de Advogados Maria da Luz", "ML"),
            ("Advogados Associados", "AA"),
            ("<script>", "S"),
            ("***", ""),
        ] {
            assert_eq!(initials(name), expected, "{name}");
        }
    }
}
