//! Text accepted by the city's schema (`tpString`, `tpStringQuebraLinha`): Latin-1 only.

use unicode_normalization::UnicodeNormalization;

/// Text ready to send, and the characters the city has no way to receive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CityText {
    pub text: String,
    pub unsupported: Vec<char>,
}

/// Replaces common typographic characters by their Latin-1 equivalent and collapses spaces. Any other
/// character outside the schema stays listed in `unsupported`, so the user decides how to write it.
pub fn to_city_text(raw: &str) -> CityText {
    collect(raw.split_whitespace().collect::<Vec<_>>().join(" ").as_str())
}

/// Same, keeping line breaks as `|` as the manual asks for (p. 21).
pub fn to_city_multiline(raw: &str) -> CityText {
    let lines: Vec<String> = raw
        .trim()
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    collect(&lines.join("|"))
}

fn collect(raw: &str) -> CityText {
    let mut text = String::with_capacity(raw.len());
    let mut unsupported = Vec::new();
    for ch in raw.nfc() {
        if let Some(replacement) = replacement_for(ch) {
            text.push_str(replacement);
        } else if matches!(ch, ' '..='~' | '\u{a1}'..='ÿ') {
            text.push(ch);
        } else if !unsupported.contains(&ch) {
            unsupported.push(ch);
        }
    }
    CityText { text, unsupported }
}

const fn replacement_for(ch: char) -> Option<&'static str> {
    match ch {
        '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{2032}' => Some("'"),
        '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{2033}' => Some("\""),
        '\u{2010}'..='\u{2015}' | '\u{2212}' => Some("-"),
        '\u{2022}' => Some("-"),
        '\u{2026}' => Some("..."),
        '\u{200b}' | '\u{feff}' | '\u{ad}' => Some(""),
        _ => None,
    }
}
