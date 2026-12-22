//! What a font says about its codes: how many bytes each takes, its text, and its width.

use std::collections::HashMap;

use super::document::Document;
use super::reader::{Reader, Value};

const MAX_TABLE_VALUES: usize = 400_000;
/// Codes have one or two bytes.
const MAX_CODE: u32 = 0xFFFF;
/// One code stands for a letter or a short ligature; longer targets are cut.
const MAX_UNITS_PER_CODE: usize = 16;
/// Width of a glyph the font does not describe, in font-size units.
const UNKNOWN_WIDTH: f64 = 0.5;

/// One shown code: its text (`None` when the font cannot tell) and width in font-size units.
pub struct Glyph {
    pub text: Option<String>,
    pub width: f64,
    /// Word spacing applies to the one-byte code 32 only.
    pub is_space_code: bool,
}

pub struct Font {
    /// Composite fonts use two bytes per code, the others one.
    two_bytes: bool,
    to_unicode: Option<HashMap<u32, String>>,
    widths: HashMap<u32, f64>,
    default_width: f64,
    has_widths: bool,
}

impl Font {
    pub fn load(document: &Document<'_>, font: &Value) -> Self {
        let two_bytes = document.entry(font, b"Subtype").is_name(b"Type0");
        let to_unicode = document
            .lookup(font, b"ToUnicode")
            .and_then(|table| document.stream(table))
            .map(|(_, data)| unicode_table(document, &data));
        let mut loaded = Self {
            two_bytes,
            to_unicode,
            widths: HashMap::new(),
            default_width: UNKNOWN_WIDTH,
            has_widths: false,
        };
        if two_bytes {
            loaded.composite_widths(document, font);
        } else {
            loaded.simple_widths(document, font);
        }
        loaded
    }

    /// False when positions after a text run are a guess, as with the standard fonts.
    pub fn has_widths(&self) -> bool {
        self.has_widths
    }

    pub fn glyphs<'t>(&'t self, text: &'t [u8]) -> impl Iterator<Item = Glyph> + 't {
        let size = if self.two_bytes { 2 } else { 1 };
        text.chunks(size).map(|code| self.glyph(code))
    }

    fn glyph(&self, bytes: &[u8]) -> Glyph {
        let code = bytes.iter().fold(0_u32, |code, byte| code << 8 | u32::from(*byte));
        let text = match &self.to_unicode {
            Some(table) => table.get(&code).cloned(),
            None if self.two_bytes => None,
            None => windows_1252(code as u8).map(String::from),
        };
        Glyph {
            text,
            width: self.widths.get(&code).copied().unwrap_or(self.default_width),
            is_space_code: !self.two_bytes && code == 32,
        }
    }

    fn simple_widths(&mut self, document: &Document<'_>, font: &Value) {
        let Value::Array(widths) = document.entry(font, b"Widths") else {
            return;
        };
        let scale = self.scale(document, font);
        let first = document.entry(font, b"FirstChar").index().unwrap_or(0) as u32;
        let widths = widths.iter().map(|w| document.resolve(w).number().unwrap_or(0.0));
        self.has_widths = self.add_widths(document, (first..=0xFF).zip(widths), scale);
    }

    /// Widths are thousandths of the font size, except in Type 3 fonts, which bring their own matrix.
    fn scale(&self, document: &Document<'_>, font: &Value) -> f64 {
        let own = match document.entry(font, b"FontMatrix") {
            Value::Array(matrix) => matrix.first().and_then(Value::number),
            _ => None,
        };
        own.unwrap_or(0.001).abs()
    }

    /// `/W` holds runs of `first [w w w]` or `first last w`.
    fn composite_widths(&mut self, document: &Document<'_>, font: &Value) {
        let Value::Array(descendants) = document.entry(font, b"DescendantFonts") else {
            return;
        };
        let descendant = descendants.first().map_or(Value::Null, |d| document.resolve(d));
        self.default_width = document.entry(&descendant, b"DW").number().unwrap_or(1000.0) * 0.001;
        self.has_widths = true;
        let Value::Array(runs) = document.entry(&descendant, b"W") else {
            return;
        };
        if document.spend(runs.len()).is_none() {
            return;
        }
        let mut items = runs.iter().map(|item| document.resolve(item));
        while let (Some(first), Some(next)) = (items.next().and_then(|v| v.index()), items.next()) {
            let codes = first as u32..=MAX_CODE;
            let added = match (&next, next.index()) {
                (Value::Array(widths), _) => {
                    let widths = widths.iter().map(|w| w.number().unwrap_or(0.0));
                    self.add_widths(document, codes.zip(widths), 0.001)
                }
                (_, Some(last)) => {
                    let width = items.next().and_then(|v| v.number()).unwrap_or(0.0);
                    let count = (last + 1).saturating_sub(first);
                    self.add_widths(document, codes.take(count).map(|code| (code, width)), 0.001)
                }
                _ => return,
            };
            if !added {
                return;
            }
        }
    }

    /// False when the file declared too many font entries.
    fn add_widths(&mut self, document: &Document<'_>, widths: impl Iterator<Item = (u32, f64)>, scale: f64) -> bool {
        for (code, width) in widths {
            if !document.reserve_font_entries(1) {
                return false;
            }
            self.widths.insert(code, width * scale);
        }
        true
    }
}

/// Reads a `ToUnicode` table: `bfchar` pairs and `bfrange` triples.
fn unicode_table(document: &Document<'_>, data: &[u8]) -> HashMap<u32, String> {
    let mut table = HashMap::new();
    let mut pending: Vec<Value> = Vec::new();
    let mut reader = Reader::new(data, 0, MAX_TABLE_VALUES);
    while let Some(value) = reader.value() {
        let Value::Word(word) = &value else {
            pending.push(value);
            continue;
        };
        match word.as_ref() {
            b"endbfchar" => pending
                .as_chunks::<2>()
                .0
                .iter()
                .for_each(|pair| add_char(document, &mut table, pair)),
            b"endbfrange" => pending
                .as_chunks::<3>()
                .0
                .iter()
                .for_each(|range| add_range(document, &mut table, range)),
            _ => {}
        }
        pending.clear();
    }
    table
}

fn add_char(document: &Document<'_>, table: &mut HashMap<u32, String>, pair: &[Value]) {
    if let [Value::Text(code), Value::Text(text)] = pair
        && document.reserve_font_entries(1)
    {
        table.insert(code_of(code), utf16(&units(text)));
    }
}

fn add_range(document: &Document<'_>, table: &mut HashMap<u32, String>, range: &[Value]) {
    let [Value::Text(first), Value::Text(last), target] = range else {
        return;
    };
    let (first, last) = (code_of(first), code_of(last));
    let count = last.saturating_sub(first).min(0xFFFF) + 1;
    if last < first {
        return;
    }
    match target {
        Value::Array(texts) => {
            for (code, text) in (first..=last).zip(texts.iter()) {
                add_char(
                    document,
                    table,
                    &[Value::Text(code.to_be_bytes()[..].into()), text.clone()],
                );
            }
        }
        Value::Text(text) if document.reserve_font_entries(count as usize) => {
            let start = units(text);
            table.extend((0..count).map(|step| (first + step, utf16(&stepped(&start, step)))));
        }
        _ => {}
    }
}

/// The target of the `step`-th code in a range: only the last unit counts up.
fn stepped(start: &[u16], step: u32) -> Vec<u16> {
    let mut units = start.to_vec();
    if let Some(last) = units.last_mut() {
        *last = last.wrapping_add(step as u16);
    }
    units
}

fn code_of(bytes: &[u8]) -> u32 {
    bytes.iter().take(4).fold(0, |code, byte| code << 8 | u32::from(*byte))
}

fn units(bytes: &[u8]) -> Vec<u16> {
    match bytes {
        [single] => vec![u16::from(*single)],
        _ => bytes
            .as_chunks::<2>()
            .0
            .iter()
            .take(MAX_UNITS_PER_CODE)
            .map(|pair| u16::from_be_bytes(*pair))
            .collect(),
    }
}

fn utf16(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// Fonts without a `ToUnicode` table are read as Windows-1252, the usual encoding of Western PDFs.
fn windows_1252(byte: u8) -> Option<char> {
    const HIGH: [char; 32] = [
        '€', '\0', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\0', 'Ž', '\0', '\0', '‘', '’', '“', '”',
        '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\0', 'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9F => Some(HIGH[usize::from(byte - 0x80)]).filter(|c| *c != '\0'),
        0x20..=0x7E | 0xA0..=0xFF => Some(char::from(byte)),
        b'\t' | b'\n' | b'\r' => Some(' '),
        _ => None,
    }
}
