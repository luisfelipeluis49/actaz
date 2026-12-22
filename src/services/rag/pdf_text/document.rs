//! Finds the objects of a PDF without trusting its cross-reference table.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::Read;

use flate2::read::ZlibDecoder;

use super::reader::{Reader, Value, is_space};

const MAX_STREAM: usize = 16 * 1024 * 1024;
/// Bytes parsed, read, and inflated for one file, counting repeats.
const MAX_WORK: usize = 256 * 1024 * 1024;
/// Object streams stay in memory while the file is read.
const MAX_PACKED: usize = 64 * 1024 * 1024;
/// Entries of all font tables together. One short line can declare 65,536 of them.
const MAX_FONT_ENTRIES: usize = 2_000_000;
const MAX_OBJECTS: usize = 300_000;
const MAX_VALUES_PER_OBJECT: usize = 200_000;
const MAX_REFERENCE_HOPS: usize = 8;

/// Where an object starts: in the file, or inside an inflated object stream.
#[derive(Clone, Copy)]
struct Place {
    packed: Option<usize>,
    offset: usize,
}

pub struct Document<'a> {
    bytes: &'a [u8],
    packed: Vec<Vec<u8>>,
    index: HashMap<u32, Place>,
    work_left: Cell<usize>,
    font_entries_left: Cell<usize>,
}

impl<'a> Document<'a> {
    pub fn open(bytes: &'a [u8]) -> Self {
        let mut document = Self {
            bytes,
            packed: Vec::new(),
            index: HashMap::new(),
            work_left: Cell::new(MAX_WORK),
            font_entries_left: Cell::new(MAX_FONT_ENTRIES),
        };
        let object_streams = document.index_file();
        let mut unpacked = HashMap::new();
        for id in object_streams {
            document.unpack(id, &mut unpacked);
        }
        for (id, place) in unpacked {
            document.index.entry(id).or_insert(place);
        }
        document
    }

    /// Records every `N G obj` in the file (the last one wins) and returns the object streams in file order.
    fn index_file(&mut self) -> Vec<u32> {
        let mut object_streams = Vec::new();
        let mut current = None;
        let mut pos = 0;
        while pos < self.bytes.len() && self.index.len() < MAX_OBJECTS {
            let rest = &self.bytes[pos..];
            if rest.starts_with(b"obj") {
                current = object_id(&self.bytes[..pos]).map(|id| (id, pos + 3)).or(current);
                self.index
                    .extend(current.filter(|(_, start)| *start == pos + 3).map(in_file));
                pos += 3;
            } else if is_stream_start(self.bytes, pos) {
                let packed = current.filter(|(_, start)| contains(&self.bytes[*start..pos], b"/ObjStm"));
                object_streams.extend(packed.map(|(id, _)| id));
                pos += find(rest, b"endstream").map_or(rest.len(), |end| end + 9);
            } else {
                pos += 1;
            }
        }
        object_streams
    }

    /// Lists the objects inside an object stream: `N` pairs of id and offset, then the objects from `First`.
    fn unpack(&mut self, id: u32, unpacked: &mut HashMap<u32, Place>) {
        let Some((dict, data)) = self.stream(&Value::Ref(id)) else {
            return;
        };
        if self.packed.iter().map(Vec::len).sum::<usize>() + data.len() > MAX_PACKED {
            return;
        }
        let count = self.entry(&dict, b"N").index().unwrap_or(0).min(MAX_OBJECTS);
        let first = self.entry(&dict, b"First").index().unwrap_or(0);
        let mut header = Reader::new(&data, 0, count * 2);
        for _ in 0..count {
            let pair = (header.value(), header.value());
            let (Some(Some(id)), Some(Some(offset))) = (pair.0.map(|v| v.index()), pair.1.map(|v| v.index())) else {
                break;
            };
            let place = Place {
                packed: Some(self.packed.len()),
                offset: first + offset,
            };
            unpacked.insert(id as u32, place);
        }
        self.packed.push(data);
    }

    /// The document catalogue, from the last `/Root` in a trailer or cross-reference stream.
    pub fn root(&self) -> Option<Value> {
        let at = self.bytes.windows(5).rposition(|w| w == b"/Root")?;
        let reference = Reader::new(self.bytes, at + 5, 4).value()?;
        Some(self.resolve(&reference)).filter(|root| matches!(root, Value::Dict(_)))
    }

    fn object(&self, id: u32) -> Option<(Value, usize)> {
        let place = self.index.get(&id)?;
        let buffer = match place.packed {
            Some(packed) => self.packed.get(packed)?.as_slice(),
            None => self.bytes,
        };
        let mut reader = Reader::new(buffer, place.offset, MAX_VALUES_PER_OBJECT);
        let value = reader.value();
        reader.skip_space();
        self.spend(reader.pos().saturating_sub(place.offset))?;
        Some((value?, reader.pos()))
    }

    /// Follows references to the value itself; a missing object is `Null`.
    pub fn resolve(&self, value: &Value) -> Value {
        let mut value = value.clone();
        for _ in 0..MAX_REFERENCE_HOPS {
            let Value::Ref(id) = value else {
                return value;
            };
            value = self.object(id).map_or(Value::Null, |(object, _)| object);
        }
        Value::Null
    }

    /// The resolved value of `key`; `Null` when it is missing.
    pub fn entry(&self, dict: &Value, key: &[u8]) -> Value {
        dict.get(key).map_or(Value::Null, |value| self.resolve(value))
    }

    /// The dictionary and decoded data of a stream object. Only plain and Flate streams are read.
    pub fn stream(&self, reference: &Value) -> Option<(Value, Vec<u8>)> {
        let Value::Ref(id) = reference else {
            return None;
        };
        if self.index.get(id)?.packed.is_some() {
            return None;
        }
        let (dict, end) = self.object(*id)?;
        let raw = self.raw_stream(&dict, end)?;
        let filter = match self.entry(&dict, b"Filter") {
            Value::Array(filters) if filters.len() == 1 => self.resolve(&filters[0]),
            Value::Array(filters) if filters.is_empty() => Value::Null,
            other => other,
        };
        self.spend(raw.len())?;
        let data = match filter {
            Value::Null => raw[..raw.len().min(MAX_STREAM)].to_vec(),
            Value::Name(name) if name == b"FlateDecode" || name == b"Fl" => self.inflate(raw)?,
            _ => return None,
        };
        Some((dict, data))
    }

    fn raw_stream(&self, dict: &Value, end: usize) -> Option<&'a [u8]> {
        let rest = self.bytes.get(end..)?.strip_prefix(b"stream")?;
        let rest = rest.strip_prefix(b"\r").unwrap_or(rest);
        let rest = rest.strip_prefix(b"\n").unwrap_or(rest);
        let declared = self
            .entry(dict, b"Length")
            .index()
            .and_then(|length| rest.split_at_checked(length));
        if let Some((data, after)) = declared
            && after
                .iter()
                .position(|b| !is_space(*b))
                .is_some_and(|at| after[at..].starts_with(b"endstream"))
        {
            return Some(data);
        }
        find(rest, b"endstream").map(|length| &rest[..length])
    }

    /// Inflates within the limits. A damaged stream keeps what came before the damage.
    fn inflate(&self, raw: &[u8]) -> Option<Vec<u8>> {
        let limit = MAX_STREAM.min(self.work_left.get());
        let mut data = Vec::new();
        let _ = ZlibDecoder::new(raw).take(limit as u64 + 1).read_to_end(&mut data);
        self.spend(data.len())?;
        (data.len() <= limit).then_some(data)
    }

    /// Counts work against the file's budget; `None` once it is used up, and from then on.
    fn spend(&self, bytes: usize) -> Option<()> {
        let left = self.work_left.get().checked_sub(bytes);
        self.work_left.set(left.unwrap_or(0));
        left.filter(|left| *left > 0).map(|_| ())
    }

    /// Reserves room for font table entries; false when the file already declared too many.
    pub fn reserve_font_entries(&self, count: usize) -> bool {
        let left = self.font_entries_left.get().checked_sub(count);
        self.font_entries_left.set(left.unwrap_or(0));
        left.is_some()
    }
}

fn in_file((id, offset): (u32, usize)) -> (u32, Place) {
    (id, Place { packed: None, offset })
}

/// The object number in `… 12 0 ` just before the `obj` keyword.
fn object_id(before: &[u8]) -> Option<u32> {
    let tail = &before[before.len().saturating_sub(24)..];
    let mut parts = tail.rsplit(|b| is_space(*b)).filter(|part| !part.is_empty());
    let generation = parts.next()?;
    let digits = parts.next()?;
    let digits = &digits[digits.iter().rposition(|b| !b.is_ascii_digit()).map_or(0, |at| at + 1)..];
    if !tail.last().copied().is_some_and(is_space) || !generation.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

fn is_stream_start(bytes: &[u8], pos: usize) -> bool {
    bytes[pos..].starts_with(b"stream")
        && matches!(bytes.get(pos + 6), Some(b'\r' | b'\n'))
        && !bytes[..pos].ends_with(b"end")
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    find(haystack, needle).is_some()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}
