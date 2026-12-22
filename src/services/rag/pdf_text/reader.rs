//! Reads PDF tokens: the same syntax serves objects, `ToUnicode` tables, and page contents.

use std::rc::Rc;

const MAX_DEPTH: usize = 24;
/// Room for the ` 0 R` after an object number.
const MAX_REFERENCE_TAIL: usize = 32;

/// Copies share their contents, so copying a large value costs nothing.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Number(f64),
    Name(Rc<[u8]>),
    Text(Rc<[u8]>),
    Array(Rc<Vec<Value>>),
    Dict(Rc<Vec<(Rc<[u8]>, Value)>>),
    Ref(u32),
    /// An operator or keyword, such as `Tj` or `endbfchar`.
    Word(Rc<[u8]>),
}

impl Value {
    pub fn get(&self, key: &[u8]) -> Option<&Value> {
        match self {
            Value::Dict(entries) => entries
                .iter()
                .find(|(name, _)| name.as_ref() == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    /// How many entries `get` may look through.
    pub fn entries(&self) -> usize {
        match self {
            Value::Dict(entries) => entries.len(),
            _ => 0,
        }
    }

    pub fn number(&self) -> Option<f64> {
        match self {
            Value::Number(number) => Some(*number),
            _ => None,
        }
    }

    /// A number used as a count, offset, or code; `None` when negative, fractional, or too large.
    pub fn index(&self) -> Option<usize> {
        self.number()
            .filter(|n| *n >= 0.0 && *n <= f64::from(u32::MAX) && n.fract() == 0.0)
            .map(|n| n as usize)
    }

    pub fn is_name(&self, name: &[u8]) -> bool {
        matches!(self, Value::Name(own) if own.as_ref() == name)
    }
}

pub struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
    /// Values this reader may still produce, nested ones included.
    values_left: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8], pos: usize, max_values: usize) -> Self {
        Self {
            bytes,
            pos,
            values_left: max_values,
        }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    /// Allows this many values from here on.
    pub fn renew(&mut self, max_values: usize) {
        self.values_left = max_values;
    }

    /// The next value; `None` at the end of the data or when a limit is reached.
    pub fn value(&mut self) -> Option<Value> {
        self.nested(MAX_DEPTH)
    }

    fn nested(&mut self, depth: usize) -> Option<Value> {
        self.skip_space();
        self.values_left = self.values_left.checked_sub(1)?;
        let depth = depth.checked_sub(1)?;
        match self.peek()? {
            b'/' => Some(Value::Name(self.name().into())),
            b'(' => Some(Value::Text(self.literal().into())),
            b'<' if self.rest().starts_with(b"<<") => self.dict(depth),
            b'<' => Some(Value::Text(self.hex().into())),
            b'[' => self.array(depth),
            stray @ (b']' | b'>' | b')' | b'{' | b'}') => {
                self.pos += 1;
                Some(Value::Word([stray].into()))
            }
            _ => Some(self.word()),
        }
    }

    fn rest(&self) -> &'a [u8] {
        self.bytes.get(self.pos..).unwrap_or_default()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn take(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.pos += 1;
        Some(byte)
    }

    /// Skips white space and `%` comments.
    pub fn skip_space(&mut self) {
        while let Some(byte) = self.peek() {
            if byte == b'%' {
                self.skip_while(|b| b != b'\n' && b != b'\r');
            } else if is_space(byte) {
                self.pos += 1;
            } else {
                return;
            }
        }
    }

    fn skip_while(&mut self, keep: impl Fn(u8) -> bool) -> &'a [u8] {
        let rest = self.rest();
        let length = rest.iter().position(|b| !keep(*b)).unwrap_or(rest.len());
        self.pos += length;
        &rest[..length]
    }

    fn name(&mut self) -> Vec<u8> {
        self.pos += 1;
        let raw = self.skip_while(is_regular);
        let mut name = Vec::with_capacity(raw.len());
        let mut at = 0;
        while let Some(&byte) = raw.get(at) {
            let escaped = (byte == b'#')
                .then(|| raw.get(at + 1..at + 3).and_then(hex_byte))
                .flatten();
            name.push(escaped.unwrap_or(byte));
            at += if escaped.is_some() { 3 } else { 1 };
        }
        name
    }

    fn literal(&mut self) -> Vec<u8> {
        self.pos += 1;
        let mut out = Vec::new();
        let mut open = 1_usize;
        while let Some(byte) = self.take() {
            match byte {
                b'\\' => {
                    out.extend(self.escape());
                    continue;
                }
                b'(' => open += 1,
                b')' => open -= 1,
                _ => {}
            }
            if open == 0 {
                break;
            }
            out.push(byte);
        }
        out
    }

    /// The byte after a backslash; `None` for an escaped line break.
    fn escape(&mut self) -> Option<u8> {
        match self.take()? {
            b'n' => Some(b'\n'),
            b'r' => Some(b'\r'),
            b't' => Some(b'\t'),
            b'b' => Some(8),
            b'f' => Some(12),
            b'\n' => None,
            b'\r' => {
                self.pos += usize::from(self.peek() == Some(b'\n'));
                None
            }
            digit @ b'0'..=b'7' => Some(self.octal(digit)),
            other => Some(other),
        }
    }

    fn octal(&mut self, first: u8) -> u8 {
        let mut code = u32::from(first - b'0');
        for _ in 0..2 {
            let Some(digit @ b'0'..=b'7') = self.peek() else {
                break;
            };
            code = code * 8 + u32::from(digit - b'0');
            self.pos += 1;
        }
        code as u8
    }

    fn hex(&mut self) -> Vec<u8> {
        self.pos += 1;
        let mut digits: Vec<u8> = self.skip_while(|b| b != b'>').to_vec();
        self.pos = (self.pos + 1).min(self.bytes.len());
        digits.retain(u8::is_ascii_hexdigit);
        if digits.len() % 2 == 1 {
            digits.push(b'0');
        }
        digits.chunks(2).filter_map(hex_byte).collect()
    }

    fn array(&mut self, depth: usize) -> Option<Value> {
        self.pos += 1;
        let mut items = Vec::new();
        loop {
            self.skip_space();
            if self.peek()? == b']' {
                self.pos += 1;
                return Some(Value::Array(items.into()));
            }
            items.push(self.nested(depth)?);
        }
    }

    fn dict(&mut self, depth: usize) -> Option<Value> {
        self.pos += 2;
        let mut entries = Vec::new();
        loop {
            self.skip_space();
            if self.rest().starts_with(b">>") {
                self.pos += 2;
                return Some(Value::Dict(entries.into()));
            }
            if let Value::Name(key) = self.nested(depth)? {
                entries.push((key, self.nested(depth)?));
            }
        }
    }

    fn word(&mut self) -> Value {
        let word = self.skip_while(is_regular);
        let number = std::str::from_utf8(word).ok().filter(|_| looks_numeric(word));
        match number.and_then(|text| text.parse::<f64>().ok()) {
            Some(number) => self.reference(number).unwrap_or(Value::Number(number)),
            None if word == b"null" => Value::Null,
            None => Value::Word(word.into()),
        }
    }

    /// `12 0 R`: the first number was read; looks a few bytes ahead for the generation and the `R`.
    fn reference(&mut self, number: f64) -> Option<Value> {
        let id = Value::Number(number).index()?;
        let rest = self.rest();
        let mut ahead = Reader::new(&rest[..rest.len().min(MAX_REFERENCE_TAIL)], 0, 0);
        ahead.skip_space();
        let generation = ahead.skip_while(|b| b.is_ascii_digit());
        ahead.skip_space();
        if generation.is_empty() || ahead.skip_while(is_regular) != b"R" {
            return None;
        }
        self.pos += ahead.pos;
        Some(Value::Ref(id as u32))
    }

    /// Skips the raw bytes of an inline image, up to its `EI`.
    pub fn skip_inline_image(&mut self) {
        let end = self
            .rest()
            .windows(4)
            .position(|w| is_space(w[0]) && &w[1..3] == b"EI" && is_space(w[3]));
        self.pos = end.map_or(self.bytes.len(), |found| self.pos + found + 3);
    }
}

fn looks_numeric(word: &[u8]) -> bool {
    word.iter()
        .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.'))
        && word.iter().any(u8::is_ascii_digit)
}

fn hex_byte(pair: &[u8]) -> Option<u8> {
    let text = std::str::from_utf8(pair).ok()?;
    u8::from_str_radix(text, 16).ok()
}

pub fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\n' | b'\r' | b'\t' | 0 | 12)
}

fn is_regular(byte: u8) -> bool {
    !is_space(byte)
        && !matches!(
            byte,
            b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
        )
}
