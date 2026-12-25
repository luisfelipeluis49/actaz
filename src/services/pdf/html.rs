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

    /// The escaped markup.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(super) fn into_string(self) -> String {
        self.0
    }
}

/// Characters above Latin-1 in both faces of the Worker's font (Liberation Serif, as `@pdfs/blood-pdf-fonts` 0.1.0 ships
/// it): Latin with Vietnamese, Greek, Cyrillic, a few combining accents, punctuation, currency, and common symbols.
/// `tests/pdf-worker.test.mjs` compares the list with the font files. Never widen it past them: a dingbat such as `✓`
/// stops the whole render.
const DRAWABLE: &[RangeInclusive<char>] = &[
    '\u{100}'..='\u{17F}',
    '\u{192}'..='\u{192}',
    '\u{1A0}'..='\u{1A1}',
    '\u{1AF}'..='\u{1B0}',
    '\u{1FA}'..='\u{1FF}',
    '\u{218}'..='\u{21B}',
    '\u{2C6}'..='\u{2DD}',
    '\u{300}'..='\u{304}',
    '\u{306}'..='\u{30C}',
    '\u{323}'..='\u{323}',
    '\u{326}'..='\u{328}',
    '\u{374}'..='\u{375}',
    '\u{37A}'..='\u{37E}',
    '\u{384}'..='\u{38A}',
    '\u{38C}'..='\u{38C}',
    '\u{38E}'..='\u{3A1}',
    '\u{3A3}'..='\u{3CE}',
    '\u{3D0}'..='\u{513}',
    '\u{51A}'..='\u{51D}',
    '\u{1E80}'..='\u{1E85}',
    '\u{1E9E}'..='\u{1E9E}',
    '\u{1EA0}'..='\u{1EF9}',
    '\u{2000}'..='\u{2010}',
    '\u{2012}'..='\u{2022}',
    '\u{2026}'..='\u{2026}',
    '\u{202A}'..='\u{2030}',
    '\u{2032}'..='\u{2034}',
    '\u{2039}'..='\u{203A}',
    '\u{203C}'..='\u{203C}',
    '\u{203E}'..='\u{203E}',
    '\u{2044}'..='\u{2044}',
    '\u{205E}'..='\u{205E}',
    '\u{206A}'..='\u{206F}',
    '\u{2074}'..='\u{2079}',
    '\u{207F}'..='\u{2089}',
    '\u{2090}'..='\u{2094}',
    '\u{20A0}'..='\u{20B5}',
    '\u{20BF}'..='\u{20BF}',
    '\u{2105}'..='\u{2105}',
    '\u{2113}'..='\u{2113}',
    '\u{2116}'..='\u{2117}',
    '\u{2122}'..='\u{2122}',
    '\u{2126}'..='\u{2126}',
    '\u{212E}'..='\u{212E}',
    '\u{214D}'..='\u{214E}',
    '\u{2153}'..='\u{2154}',
    '\u{215B}'..='\u{215E}',
    '\u{2184}'..='\u{2184}',
    '\u{2190}'..='\u{2195}',
    '\u{21A8}'..='\u{21A8}',
    '\u{21D4}'..='\u{21D4}',
    '\u{2202}'..='\u{2202}',
    '\u{2206}'..='\u{2206}',
    '\u{220F}'..='\u{220F}',
    '\u{2211}'..='\u{2212}',
    '\u{2215}'..='\u{2215}',
    '\u{2219}'..='\u{221A}',
    '\u{221E}'..='\u{221F}',
    '\u{2229}'..='\u{2229}',
    '\u{222B}'..='\u{222B}',
    '\u{2248}'..='\u{2248}',
    '\u{2260}'..='\u{2262}',
    '\u{2264}'..='\u{2265}',
    '\u{2302}'..='\u{2302}',
    '\u{2310}'..='\u{2310}',
    '\u{2320}'..='\u{2321}',
    '\u{25A0}'..='\u{25A1}',
    '\u{25AA}'..='\u{25AC}',
    '\u{25B2}'..='\u{25B2}',
    '\u{25BA}'..='\u{25BA}',
    '\u{25BC}'..='\u{25BC}',
    '\u{25C4}'..='\u{25C4}',
    '\u{25CA}'..='\u{25CC}',
    '\u{25CF}'..='\u{25CF}',
    '\u{25E6}'..='\u{25E6}',
    '\u{2640}'..='\u{2640}',
    '\u{2642}'..='\u{2642}',
    '\u{2660}'..='\u{2660}',
    '\u{2663}'..='\u{2663}',
    '\u{2665}'..='\u{2666}',
    '\u{2669}'..='\u{266B}',
];

/// Text the document font can draw: accents composed, control and invisible characters dropped, letters with rare
/// accents shown without them, and anything else unknown shown as `?`.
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
        // Word and phones write amounts with these narrow spaces. They keep a line together, like U+00A0.
        '\u{2007}' | '\u{202F}' => Some('\u{A0}'),
        c if c.is_whitespace() && c != '\u{A0}' => Some(' '),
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
        assert_eq!(
            printable("R$\u{202F}10,00 art.\u{2009}5º\u{A0}a\u{3000}b"),
            "R$\u{A0}10,00 art. 5º\u{A0}a b"
        );
        assert_eq!(printable("ok 😀 漢 ع ❤\u{FE0F}"), "ok ? ? ? ?");
        // Dingbats and check boxes stop a PDF/A render in blood-pdf.
        assert_eq!(printable("✓ ✔ ★ ☐ ➤"), "? ? ? ? ?");
        assert_eq!(printable("ǎ Ǆ ȧ"), "a ? a", "a rare accent is left out");
        let kept = "Nguyễn Łódź “€ 10” ‘a’ – — § 2º 1ª • № → ≤ αβγ ♥";
        assert_eq!(printable(kept), kept);
    }
}
