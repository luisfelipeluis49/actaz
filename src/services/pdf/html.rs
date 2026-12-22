//! HTML for a PDF: fixed markup and escaped text never mix.

use std::ops::RangeInclusive;

use unicode_normalization::UnicodeNormalization;

/// The body of a document. Markup can only come from the code; everything else is escaped.
#[derive(Debug, Default)]
pub struct Html(String);

impl Html {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds markup written in the code.
    pub fn markup(&mut self, markup: &'static str) -> &mut Self {
        self.0.push_str(markup);
        self
    }

    /// Adds text from anywhere, escaped.
    pub fn text(&mut self, text: &str) -> &mut Self {
        for c in printable(text).chars() {
            match c {
                '&' => self.0.push_str("&amp;"),
                '<' => self.0.push_str("&lt;"),
                '>' => self.0.push_str("&gt;"),
                '"' => self.0.push_str("&quot;"),
                '\'' => self.0.push_str("&#39;"),
                _ => self.0.push(c),
            }
        }
        self
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn into_string(self) -> String {
        self.0
    }
}

/// Characters above Latin-1 in the font the engine embeds (a reduced Liberation Serif): Latin, Greek, and Cyrillic
/// letters, combining accents, punctuation, currency, and common symbols.
const DRAWABLE: &[RangeInclusive<char>] = &[
    '\u{100}'..='\u{24F}',
    '\u{300}'..='\u{36F}',
    '\u{384}'..='\u{38A}',
    '\u{38E}'..='\u{3A1}',
    '\u{3A3}'..='\u{3CE}',
    '\u{400}'..='\u{4FF}',
    '\u{2010}'..='\u{2010}',
    '\u{2012}'..='\u{2022}',
    '\u{2026}'..='\u{2026}',
    '\u{2030}'..='\u{2030}',
    '\u{2032}'..='\u{2034}',
    '\u{2039}'..='\u{203A}',
    '\u{2044}'..='\u{2044}',
    '\u{2074}'..='\u{2079}',
    '\u{207F}'..='\u{2089}',
    '\u{20A0}'..='\u{20B5}',
    '\u{2116}'..='\u{2117}',
    '\u{2122}'..='\u{2122}',
    '\u{2126}'..='\u{2126}',
    '\u{2153}'..='\u{2154}',
    '\u{215B}'..='\u{215E}',
    '\u{2190}'..='\u{2195}',
    '\u{2202}'..='\u{2202}',
    '\u{2206}'..='\u{2206}',
    '\u{2211}'..='\u{2212}',
    '\u{2215}'..='\u{2215}',
    '\u{221A}'..='\u{221A}',
    '\u{221E}'..='\u{221E}',
    '\u{2248}'..='\u{2248}',
    '\u{2260}'..='\u{2260}',
    '\u{2264}'..='\u{2265}',
    '\u{25A0}'..='\u{25A1}',
    '\u{25CF}'..='\u{25CF}',
];

/// Text the document font can draw: accents composed, control and invisible characters dropped, letters with rare
/// accents shown without them, and anything else unknown shown as `?`. PDF/A forbids characters without a glyph.
pub(super) fn printable(text: &str) -> String {
    text.nfc().filter_map(drawn).collect()
}

fn drawn(c: char) -> Option<char> {
    match c {
        '\n' | '\r' | '\t' | '\u{2028}' | '\u{2029}' => Some(' '),
        // Soft hyphen, zero-width characters, and direction marks, which can disguise what a text says.
        '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' => None,
        '\u{34F}' | '\u{FE00}'..='\u{FE0F}' => None,
        c if c.is_control() => None,
        '\u{2011}' => Some('-'),
        c if is_drawable(c) => Some(c),
        _ => std::iter::once(c)
            .nfd()
            .next()
            .filter(|base| is_drawable(*base))
            .or(Some('?')),
    }
}

fn is_drawable(c: char) -> bool {
    c < '\u{100}' || DRAWABLE.iter().any(|range| range.contains(&c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_cannot_become_markup() {
        let mut html = Html::new();
        html.markup("<p title=\"").text("a\" onx='1'><b>&amp;").markup("\">");
        assert_eq!(
            html.into_string(),
            "<p title=\"a&quot; onx=&#39;1&#39;&gt;&lt;b&gt;&amp;amp;\">"
        );
    }

    #[test]
    fn only_drawable_characters_are_kept() {
        assert_eq!(printable("ac\u{327}a\u{303}o"), "ação");
        assert_eq!(printable("a\u{202E}b\u{200B}c\u{7}d\u{AD}e"), "abcde");
        assert_eq!(printable("ok 😀 漢 ع ❤\u{FE0F}"), "ok ? ? ? ?");
        assert_eq!(printable("Nguyễn Thị"), "Nguyen Thi");
        assert_eq!(printable("Łódź “€ 10” – § 2º → αβγ"), "Łódź “€ 10” – § 2º → αβγ");
    }

    /// A character without a glyph has no text in the file, so it would be missing here.
    #[tokio::test]
    async fn every_drawable_character_has_a_glyph() {
        let latin = ' '..='\u{FF}';
        let all: String = std::iter::once(&latin)
            .chain(DRAWABLE)
            .flat_map(|range| range.clone())
            .filter(|c| !c.is_control() && !c.is_whitespace())
            .map(|c| format!("x{c} "))
            .collect();
        let mut body = Html::new();
        body.markup("<p>").text(&all).markup("</p>");
        let document = crate::services::pdf::Document {
            title: String::new(),
            style: "",
            body,
        };
        let text = crate::services::pdf::printed_text(document).await;
        let read: std::collections::HashSet<&str> = text.split_whitespace().collect();
        let expected = printable(&all);
        let missing: Vec<&str> = expected
            .split_whitespace()
            .filter(|word| !read.contains(word))
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
