//! Runs the text operators of page contents and decides, from positions, where words and lines end.

use std::collections::HashMap;
use std::rc::Rc;

use super::document::Document;
use super::font::Font;
use super::reader::{Reader, Value};

const MAX_OPERATORS: usize = 5_000_000;
/// Values before one operator. The longest real ones are `TJ` arrays, with a few thousand.
const MAX_OPERANDS: usize = 100_000;
const MAX_FORM_DEPTH: usize = 6;
const MAX_SAVED_STATES: usize = 256;
const MAX_TEXT: usize = 16 * 1024 * 1024;
const MAX_PAGE_DATA: usize = 32 * 1024 * 1024;
/// A page is a scan when a picture covers at least half an A4 sheet (in square points) and it has less text than
/// this, which leaves room for the stamp courts print on every page.
const SCAN_AREA: f64 = 250_000.0;
const SCAN_TEXT: usize = 500;
/// A horizontal gap wider than this, in font sizes, is a space the PDF did not write.
const SPACE_GAP: f64 = 0.18;
/// A baseline change larger than this, in font sizes, starts a line. Superscripts move less.
const LINE_GAP: f64 = 0.5;

type Matrix = [f64; 6];
const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `a` applied first, then `b`.
fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn moved(x: f64, y: f64, matrix: &Matrix) -> Matrix {
    multiply(&[1.0, 0.0, 0.0, 1.0, x, y], matrix)
}

#[derive(Clone)]
struct State {
    page: Matrix,
    font: Option<Rc<Font>>,
    size: f64,
    char_space: f64,
    word_space: f64,
    stretch: f64,
    leading: f64,
}

impl State {
    fn new() -> Self {
        Self {
            page: IDENTITY,
            font: None,
            size: 0.0,
            char_space: 0.0,
            word_space: 0.0,
            stretch: 1.0,
            leading: 0.0,
        }
    }
}

/// Where the last text ended on the page, and whether the font's widths make that position reliable.
struct Pen {
    x: f64,
    y: f64,
    reliable: bool,
}

/// The named fonts and objects a page or form may use, looked up once.
struct Names<'r> {
    resources: &'r Value,
    fonts: Value,
    /// Pictures and forms.
    objects: Value,
    loaded: HashMap<Rc<[u8]>, Option<Rc<Font>>>,
}

pub struct TextRun<'d, 'a> {
    document: &'d Document<'a>,
    fonts: HashMap<u32, Rc<Font>>,
    state: State,
    saved: Vec<State>,
    text: Matrix,
    line: Matrix,
    pen: Option<Pen>,
    /// Set when the text position was given explicitly since the last text.
    jumped: bool,
    operators_left: usize,
    out: String,
    known: usize,
    unknown: usize,
    picture_area: f64,
    pages: usize,
    scanned_pages: usize,
}

impl<'d, 'a> TextRun<'d, 'a> {
    pub fn new(document: &'d Document<'a>) -> Self {
        Self {
            document,
            fonts: HashMap::new(),
            state: State::new(),
            saved: Vec::new(),
            text: IDENTITY,
            line: IDENTITY,
            pen: None,
            jumped: false,
            operators_left: MAX_OPERATORS,
            out: String::new(),
            known: 0,
            unknown: 0,
            picture_area: 0.0,
            pages: 0,
            scanned_pages: 0,
        }
    }

    pub fn page(&mut self, contents: &[Value], resources: &Value) {
        self.state = State::new();
        self.saved.clear();
        self.pen = None;
        self.picture_area = 0.0;
        let text_before = self.out.len();
        let mut data = Vec::new();
        for part in contents {
            if data.len() < MAX_PAGE_DATA
                && let Some((_, part)) = self.document.stream(part)
            {
                data.extend_from_slice(&part);
                data.push(b'\n');
            }
        }
        self.run(&data, resources, MAX_FORM_DEPTH);
        self.end_line();
        self.pages += 1;
        let little_text = self.out.len() - text_before < SCAN_TEXT;
        self.scanned_pages += usize::from(little_text && self.picture_area >= SCAN_AREA);
    }

    /// The text; `None` when there is none, when more than a tenth of the codes have no Unicode value, or when most
    /// pages are scans, so the caller transcribes the pictures instead of indexing only their stamps.
    pub fn finish(self) -> Option<String> {
        let readable = self.known > 0 && self.unknown * 9 <= self.known && self.scanned_pages * 2 <= self.pages;
        (readable && !self.out.trim().is_empty()).then_some(self.out)
    }

    fn run(&mut self, data: &[u8], resources: &Value, depth: usize) {
        let mut names = Names {
            resources,
            fonts: self.document.entry(resources, b"Font"),
            objects: self.document.entry(resources, b"XObject"),
            loaded: HashMap::new(),
        };
        let mut reader = Reader::new(data, 0, MAX_OPERANDS);
        let mut operands: Vec<Value> = Vec::new();
        while let Some(value) = reader.value() {
            let Value::Word(operator) = &value else {
                operands.push(value);
                continue;
            };
            match operator.as_ref() {
                b"ID" => reader.skip_inline_image(),
                // A form runs inside this call, so nothing else may stay in memory meanwhile.
                b"Do" => {
                    let name = std::mem::take(&mut operands).into_iter().next();
                    self.draw(name.as_ref(), &names, depth);
                }
                b"Tf" => self.set_font(&operands, &mut names),
                other => self.operate(other, &operands),
            }
            operands.clear();
            reader.renew(MAX_OPERANDS);
            self.operators_left = self.operators_left.saturating_sub(1);
            if self.operators_left == 0 || self.out.len() >= MAX_TEXT {
                return;
            }
        }
    }

    fn operate(&mut self, operator: &[u8], operands: &[Value]) {
        let number = |at: usize| operands.get(at).and_then(Value::number).unwrap_or(0.0);
        match operator {
            b"q" if self.saved.len() < MAX_SAVED_STATES => self.saved.push(self.state.clone()),
            b"Q" => self.state = self.saved.pop().unwrap_or_else(State::new),
            b"cm" => self.state.page = multiply(&matrix(operands), &self.state.page),
            b"BT" => self.move_to(IDENTITY),
            b"Tm" => self.move_to(matrix(operands)),
            b"Td" => self.move_to(moved(number(0), number(1), &self.line)),
            b"TD" => {
                self.state.leading = -number(1);
                self.move_to(moved(number(0), number(1), &self.line));
            }
            b"T*" => self.next_line(),
            b"Tc" => self.state.char_space = number(0),
            b"Tw" => self.state.word_space = number(0),
            b"Tz" => self.state.stretch = number(0) / 100.0,
            b"TL" => self.state.leading = number(0),
            b"Tj" => self.show_all(operands),
            b"TJ" => {
                if let Some(Value::Array(parts)) = operands.first() {
                    self.show_all(parts);
                }
            }
            b"'" => {
                self.next_line();
                self.show_all(operands);
            }
            b"\"" => {
                (self.state.word_space, self.state.char_space) = (number(0), number(1));
                self.next_line();
                self.show_all(operands.get(2..).unwrap_or_default());
            }
            _ => {}
        }
    }

    fn move_to(&mut self, line: Matrix) {
        self.line = line;
        self.text = line;
        self.jumped = true;
    }

    fn next_line(&mut self) {
        self.move_to(moved(0.0, -self.state.leading, &self.line));
    }

    fn set_font(&mut self, operands: &[Value], names: &mut Names<'_>) {
        let [Value::Name(name), size] = operands else {
            return;
        };
        self.state.size = size.number().unwrap_or(0.0);
        if !names.loaded.contains_key(name) {
            let font = self.document.lookup(&names.fonts, name).map(|font| self.font(font));
            names.loaded.insert(name.clone(), font);
        }
        self.state.font = names.loaded.get(name).cloned().flatten();
    }

    /// Fonts are shared by pages, so each is loaded once.
    fn font(&mut self, font: &Value) -> Rc<Font> {
        let Value::Ref(id) = font else {
            return Rc::new(Font::load(self.document, font));
        };
        if let Some(loaded) = self.fonts.get(id) {
            return loaded.clone();
        }
        let loaded = Rc::new(Font::load(self.document, &self.document.resolve(font)));
        self.fonts.insert(*id, loaded.clone());
        loaded
    }

    /// `Do`: draws a picture, which only counts for its size, or runs a form.
    fn draw(&mut self, name: Option<&Value>, names: &Names<'_>, depth: usize) {
        let Some(Value::Name(name)) = name else {
            return;
        };
        let Some(reference) = self.document.lookup(&names.objects, name) else {
            return;
        };
        let kind = self.document.entry(&self.document.resolve(reference), b"Subtype");
        if kind.is_name(b"Image") {
            let [a, b, c, d, ..] = self.state.page;
            self.picture_area += (a * d - b * c).abs();
        } else if kind.is_name(b"Form") && depth > 0 {
            self.form(reference, names, depth - 1);
        }
    }

    /// Runs a form: a piece of page kept as its own object, such as a letterhead or a signature stamp.
    fn form(&mut self, reference: &Value, names: &Names<'_>, depth: usize) {
        let Some((form, data)) = self.document.stream(reference) else {
            return;
        };
        let own = self.document.entry(&form, b"Resources");
        let resources = if matches!(own, Value::Dict(_)) {
            &own
        } else {
            names.resources
        };
        let (state, saved) = (self.state.clone(), std::mem::take(&mut self.saved));
        if let Value::Array(own) = self.document.entry(&form, b"Matrix") {
            self.state.page = multiply(&matrix(&own), &self.state.page);
        }
        self.run(&data, resources, depth);
        (self.state, self.saved) = (state, saved);
    }

    /// Strings are shown; numbers between them shift the next one, in thousandths of the font size.
    fn show_all(&mut self, parts: &[Value]) {
        for part in parts {
            match part {
                Value::Text(text) => self.show(text),
                Value::Number(shift) => {
                    let shift = -shift / 1000.0 * self.state.size * self.state.stretch;
                    self.text = moved(shift, 0.0, &self.text);
                }
                _ => {}
            }
        }
    }

    fn show(&mut self, text: &[u8]) {
        let Some(font) = self.state.font.clone() else {
            return;
        };
        for (at, glyph) in font.glyphs(text).enumerate() {
            if self.out.len() >= MAX_TEXT {
                return;
            }
            if at == 0 {
                self.separate(glyph.text.as_deref().unwrap_or_default());
            }
            match glyph.text {
                Some(text) => {
                    self.known += 1;
                    self.out.push_str(&text);
                }
                None => self.unknown += 1,
            }
            let word_space = if glyph.is_space_code {
                self.state.word_space
            } else {
                0.0
            };
            let advance = glyph.width * self.state.size + self.state.char_space + word_space;
            self.text = moved(advance * self.state.stretch, 0.0, &self.text);
        }
        let end = multiply(&self.text, &self.state.page);
        self.pen = Some(Pen {
            x: end[4],
            y: end[5],
            reliable: font.has_widths(),
        });
        self.jumped = false;
    }

    /// Adds the line break or space that the position of the next text implies.
    fn separate(&mut self, next: &str) {
        let Some(pen) = &self.pen else {
            return;
        };
        let at = multiply(&self.text, &self.state.page);
        let (length, size) = (at[0].hypot(at[1]), self.state.size.abs() * at[2].hypot(at[3]));
        if length == 0.0 || size == 0.0 {
            return;
        }
        let (dx, dy) = (at[4] - pen.x, at[5] - pen.y);
        let along = (dx * at[0] + dy * at[1]) / length;
        let across = (dy * at[0] - dx * at[1]) / length;
        let guessed = self.jumped && !pen.reliable;
        if across.abs() > LINE_GAP * size {
            self.end_line();
        } else if (guessed || along > SPACE_GAP * size || along < -size)
            && !next.starts_with(char::is_whitespace)
            && !self.out.ends_with(char::is_whitespace)
        {
            self.out.push(' ');
        }
    }

    fn end_line(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }
}

fn matrix(operands: &[Value]) -> Matrix {
    let mut matrix = IDENTITY;
    if operands.len() == 6 {
        for (slot, operand) in matrix.iter_mut().zip(operands) {
            *slot = operand.number().unwrap_or(0.0);
        }
    }
    matrix
}
