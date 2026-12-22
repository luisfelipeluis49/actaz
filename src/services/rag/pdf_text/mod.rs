//! Text of a PDF, read through its fonts (ADR 0088).
//!
//! Most PDFs do not store letters: they store glyph codes, and each font carries a `ToUnicode` table that turns the
//! codes back into text. This reader follows pages, fonts, and positions, so words come back whole and accented.
//!
//! Uploads are untrusted. Nothing here panics or recurses without a limit, and the work per file is bounded: bytes
//! parsed, searched, and inflated, dictionary lookups, font table entries, pages, operators and their operands, nesting,
//! and output. A small file that points many times at one large object spends the same budget as a large file.

mod content;
mod document;
mod font;
mod reader;
#[cfg(test)]
mod tests;

use content::TextRun;
use document::{Document, MAX_WORK};
use reader::Value;
use unicode_normalization::UnicodeNormalization;

const MAX_PAGES: usize = 5_000;
const MAX_TREE_DEPTH: usize = 32;

/// What the font-aware reader found.
#[derive(Debug, PartialEq, Eq)]
pub enum PdfText {
    /// The file has no page tree this reader understands.
    NoPages,
    /// The file is encrypted, or has pages but no text, or most glyph codes have no Unicode value.
    Unreadable,
    Text(String),
}

pub fn read(bytes: &[u8]) -> PdfText {
    read_within(bytes, MAX_WORK)
}

fn read_within(bytes: &[u8], max_work: usize) -> PdfText {
    let document = Document::open(bytes, max_work);
    let mut pages = Pages {
        document: &document,
        text: TextRun::new(&document),
        read: 0,
        visits_left: MAX_PAGES * 2,
    };
    if let Some(root) = document.root() {
        pages.walk(&document.entry(&root, b"Pages"), &Value::Null, MAX_TREE_DEPTH);
    }
    match (pages.read, pages.text.finish()) {
        (0, _) if document.is_encrypted() => PdfText::Unreadable,
        (0, _) => PdfText::NoPages,
        (_, Some(text)) => PdfText::Text(normalize(&text)),
        (_, None) => PdfText::Unreadable,
    }
}

/// Walks the page tree in reading order. Each page is read on the spot, so only one is in memory.
struct Pages<'d, 'a> {
    document: &'d Document<'a>,
    text: TextRun<'d, 'a>,
    read: usize,
    visits_left: usize,
}

impl Pages<'_, '_> {
    /// `inherited` are the resources of the closest ancestor that has its own.
    fn walk(&mut self, node: &Value, inherited: &Value, depth: usize) {
        if depth == 0 || self.visits_left == 0 || self.read >= MAX_PAGES || !matches!(node, Value::Dict(_)) {
            return;
        }
        self.visits_left -= 1;
        let own = self.document.entry(node, b"Resources");
        let resources = if matches!(own, Value::Dict(_)) { &own } else { inherited };
        if let Value::Array(kids) = self.document.entry(node, b"Kids") {
            for kid in kids.iter() {
                self.walk(&self.document.resolve(kid), resources, depth - 1);
            }
        } else {
            self.read += 1;
            self.text.page(&self.contents(node), resources);
        }
    }

    /// `/Contents` is one stream or a list of them; the references are kept, not the data.
    fn contents(&self, page: &Value) -> Vec<Value> {
        let Some(reference) = self.document.lookup(page, b"Contents") else {
            return Vec::new();
        };
        match self.document.resolve(reference) {
            Value::Array(parts) => parts.to_vec(),
            _ => vec![reference.clone()],
        }
    }
}

/// Splits ligatures, composes accents, and drops soft hyphens, so a search for "fiança" finds it.
fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{FB00}'..='\u{FB06}' => out.extend(std::iter::once(c).nfkc()),
            '\u{00A0}' | '\u{202F}' => out.push(' '),
            '\u{00AD}' | '\0' => {}
            _ => out.push(c),
        }
    }
    out.nfc().collect()
}
