//! DJEN daily caderno: metadata, download and a streaming scan (#89, ADR 0016 decision 3).
//!
//! What a caderno is (inspected 2026-12-03 on one small tribunal's file, streamed in memory and discarded):
//! - `GET /api/v1/caderno/{sigla}/{yyyy-mm-dd}/D` answers JSON metadata: `status` ("Processado" or
//!   "Sem comunicações"), `versao`, `total_comunicacoes`, `numero_paginas`, `tamanho_bytes` (a number, or `""` when
//!   empty), `hash` (SHA-256 hex of the file, or `""`) and `url`, a presigned download link valid for about
//!   5 minutes. Fetch the metadata right before downloading; never log the URL.
//! - The file is a ZIP (`application/x-zip`) with one deflated JSON entry per page of 1,000 communications
//!   (`{SIGLA}-D-{date}_{n}.json`), each `{ "count": n, "items": [...] }` with the same item shape as the search
//!   API. Local headers carry the sizes (general-purpose flag bit 3 unset), and no ZIP64 was seen.
//! - The SHA-256 in the metadata covers the ZIP bytes.
//!
//! The scan reads the ZIP sequentially from a stream (local headers only, never the central directory), hashes every
//! byte, inflates one entry at a time with a size cap, and hands each item to a callback that keeps only matches.
//! Memory is bounded by one page (about 5 MB of JSON), never by the day's size (TJSP: about 124 MB compressed).

use std::io::{self, Read};

use flate2::read::DeflateDecoder;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Largest uncompressed entry accepted (a page is about 5 MB).
pub const MAX_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
/// Largest download accepted (the biggest tribunal's day is about 130 MB).
pub const MAX_DOWNLOAD_BYTES: u64 = 1024 * 1024 * 1024;

const LOCAL_HEADER: u32 = 0x0403_4b50;
const CENTRAL_DIRECTORY: u32 = 0x0201_4b50;
const END_OF_CENTRAL_DIRECTORY: u32 = 0x0605_4b50;
const FLAG_DATA_DESCRIPTOR: u16 = 0x0008;
const METHOD_STORED: u16 = 0;
const METHOD_DEFLATE: u16 = 8;

/// Caderno metadata, parsed defensively (empty strings when there is no file).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CadernoMeta {
    pub status: String,
    pub version: i32,
    pub total: u64,
    pub size_bytes: Option<u64>,
    pub sha256: Option<String>,
    /// Presigned, short-lived. Never logged or stored.
    pub url: Option<String>,
}

impl CadernoMeta {
    pub fn parse(body: &Value) -> Self {
        let text = |key: &str| {
            body[key]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
        };
        let number = |key: &str| match &body[key] {
            Value::Number(n) => n.as_u64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        };

        Self {
            status: text("status").unwrap_or_default(),
            version: number("versao").and_then(|v| i32::try_from(v).ok()).unwrap_or(0),
            total: number("total_comunicacoes").unwrap_or(0),
            size_bytes: number("tamanho_bytes"),
            sha256: text("hash")
                .map(|h| h.to_ascii_lowercase())
                .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())),
            url: text("url"),
        }
    }

    /// Whether there is a file to download.
    pub fn has_file(&self) -> bool {
        self.total > 0 && self.url.is_some() && self.sha256.is_some()
    }
}

/// Why a scan stopped. Holds no content: item text and names never reach errors or logs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CadernoError {
    Io,
    NotAZip,
    DataDescriptorUnsupported,
    Zip64Unsupported,
    UnsupportedCompression,
    EntryTooLarge,
    DownloadTooLarge,
    InvalidJson,
}

impl CadernoError {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Io => "read failed",
            Self::NotAZip => "not a ZIP file",
            Self::DataDescriptorUnsupported => "ZIP data descriptors are not supported",
            Self::Zip64Unsupported => "ZIP64 is not supported",
            Self::UnsupportedCompression => "unsupported compression method",
            Self::EntryTooLarge => "entry larger than the limit",
            Self::DownloadTooLarge => "download larger than the limit",
            Self::InvalidJson => "invalid JSON page",
        }
    }
}

impl std::fmt::Display for CadernoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.reason())
    }
}

impl std::error::Error for CadernoError {}

/// What a complete scan saw. `sha256` is the hash of every byte read, to compare with the metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanStats {
    pub entries: u32,
    pub items: u64,
    pub bytes: u64,
    pub sha256: String,
}

/// Reads a caderno ZIP from `reader` and calls `on_item` for every communication, one page in memory at a time.
/// Reads to the end, so `sha256` covers the whole file.
pub fn scan<R: Read>(reader: R, mut on_item: impl FnMut(&Value)) -> Result<ScanStats, CadernoError> {
    let mut input = HashingReader::new(reader, MAX_DOWNLOAD_BYTES);
    let mut stats = ScanStats::default();

    loop {
        let signature = match read_u32(&mut input) {
            Ok(signature) => signature,
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof && stats.entries == 0 => {
                return Err(input.error_or(CadernoError::NotAZip));
            }
            Err(_) => return Err(input.error_or(CadernoError::Io)),
        };
        match signature {
            LOCAL_HEADER => {
                read_entry(&mut input, &mut on_item, &mut stats).map_err(|e| input.error_or(e))?;
                stats.entries += 1;
            }
            CENTRAL_DIRECTORY | END_OF_CENTRAL_DIRECTORY if stats.entries > 0 => break,
            _ => return Err(input.error_or(CadernoError::NotAZip)),
        }
    }

    io::copy(&mut input, &mut io::sink()).map_err(|_| input.error_or(CadernoError::Io))?;
    stats.bytes = input.bytes;
    stats.sha256 = hex::encode(input.hasher.finalize_reset());

    Ok(stats)
}

/// The fixed fields of a local file header that `read_entry` needs.
struct EntryHeader {
    flags: u16,
    method: u16,
    compressed: u32,
    uncompressed: u32,
    name_len: u64,
    extra_len: u64,
}

fn read_entry<R: Read>(
    input: &mut R,
    on_item: &mut impl FnMut(&Value),
    stats: &mut ScanStats,
) -> Result<(), CadernoError> {
    let header = read_local_header(input)?;
    let mut name = Vec::new();
    input
        .by_ref()
        .take(header.name_len)
        .read_to_end(&mut name)
        .map_err(|_| CadernoError::Io)?;
    io::copy(&mut input.by_ref().take(header.extra_len), &mut io::sink()).map_err(|_| CadernoError::Io)?;

    let mut data = input.by_ref().take(u64::from(header.compressed));
    if !name.ends_with(b".json") {
        io::copy(&mut data, &mut io::sink()).map_err(|_| CadernoError::Io)?;
        return Ok(());
    }

    let page = read_page(&mut data, &header)?;
    let parsed: Value = serde_json::from_slice(&page).map_err(|_| CadernoError::InvalidJson)?;
    drop(page);
    for item in parsed["items"].as_array().into_iter().flatten() {
        stats.items += 1;
        on_item(item);
    }

    Ok(())
}

fn read_local_header<R: Read>(input: &mut R) -> Result<EntryHeader, CadernoError> {
    let mut raw = [0u8; 26];
    input.read_exact(&mut raw).map_err(|_| CadernoError::Io)?;
    let u16_at = |i: usize| u16::from_le_bytes([raw[i], raw[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([raw[i], raw[i + 1], raw[i + 2], raw[i + 3]]);

    let header = EntryHeader {
        flags: u16_at(2),
        method: u16_at(4),
        compressed: u32_at(14),
        uncompressed: u32_at(18),
        name_len: u64::from(u16_at(22)),
        extra_len: u64::from(u16_at(24)),
    };
    if header.flags & FLAG_DATA_DESCRIPTOR != 0 {
        return Err(CadernoError::DataDescriptorUnsupported);
    }
    if header.compressed == u32::MAX || header.uncompressed == u32::MAX {
        return Err(CadernoError::Zip64Unsupported);
    }
    if u64::from(header.uncompressed) > MAX_ENTRY_BYTES {
        return Err(CadernoError::EntryTooLarge);
    }
    Ok(header)
}

/// Inflates (or copies, when stored) the entry's JSON page, then drains any bytes left after the stream.
fn read_page<D: Read>(data: &mut D, header: &EntryHeader) -> Result<Vec<u8>, CadernoError> {
    let mut page = Vec::with_capacity(header.uncompressed as usize);
    let read = match header.method {
        METHOD_DEFLATE => DeflateDecoder::new(&mut *data)
            .take(MAX_ENTRY_BYTES + 1)
            .read_to_end(&mut page),
        METHOD_STORED => data.by_ref().take(MAX_ENTRY_BYTES + 1).read_to_end(&mut page),
        _ => return Err(CadernoError::UnsupportedCompression),
    };
    read.map_err(|_| CadernoError::Io)?;
    if page.len() as u64 > MAX_ENTRY_BYTES {
        return Err(CadernoError::EntryTooLarge);
    }
    // The compressed bytes left after the deflate stream (normally none) still belong to this entry...
    io::copy(data, &mut io::sink()).map_err(|_| CadernoError::Io)?;
    Ok(page)
}

fn read_u32<R: Read>(input: &mut R) -> io::Result<u32> {
    let mut bytes = [0u8; 4];
    input.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

/// Hashes and counts every byte that passes, and refuses to read past `limit`.
struct HashingReader<R> {
    inner: R,
    hasher: Sha256,
    bytes: u64,
    limit: u64,
    over_limit: bool,
}

impl<R> HashingReader<R> {
    fn new(inner: R, limit: u64) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
            bytes: 0,
            limit,
            over_limit: false,
        }
    }

    fn error_or(&self, error: CadernoError) -> CadernoError {
        if self.over_limit {
            CadernoError::DownloadTooLarge
        } else {
            error
        }
    }
}

impl<R: Read> Read for HashingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buf)?;
        self.bytes += read as u64;
        if self.bytes > self.limit {
            self.over_limit = true;
            return Err(io::Error::other("download too large"));
        }
        self.hasher.update(&buf[..read]);
        Ok(read)
    }
}

/// A blocking [`Read`] over chunks sent from async code, so the scan can run on a blocking thread while the
/// download streams. The channel is bounded, so at most a few chunks wait in memory.
pub struct ChannelReader {
    receiver: tokio::sync::mpsc::Receiver<Vec<u8>>,
    chunk: Vec<u8>,
    position: usize,
}

impl ChannelReader {
    pub fn new(receiver: tokio::sync::mpsc::Receiver<Vec<u8>>) -> Self {
        Self {
            receiver,
            chunk: Vec::new(),
            position: 0,
        }
    }
}

impl Read for ChannelReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.position >= self.chunk.len() {
            match self.receiver.blocking_recv() {
                Some(chunk) => {
                    self.chunk = chunk;
                    self.position = 0;
                }
                None => return Ok(0),
            }
        }
        let n = buf.len().min(self.chunk.len() - self.position);
        buf[..n].copy_from_slice(&self.chunk[self.position..self.position + n]);
        self.position += n;
        Ok(n)
    }
}

/// A caderno ZIP built in memory, for tests and development fakes only (never for real data). Entries are deflated
/// like DJEN's, with sizes in the local headers.
pub fn build_test_zip(pages: &[(&str, Value)]) -> Vec<u8> {
    use flate2::Compression;
    use flate2::write::DeflateEncoder;
    use std::io::Write;

    let mut zip = Vec::new();
    let mut central = Vec::new();
    for (name, page) in pages {
        let json = serde_json::to_vec(page).unwrap_or_default();
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        let _ = encoder.write_all(&json);
        let compressed = encoder.finish().unwrap_or_default();
        let offset = zip.len() as u32;

        zip.extend(zip_header(LOCAL_HEADER, name, compressed.len(), json.len()));
        zip.extend_from_slice(name.as_bytes());
        zip.extend_from_slice(&compressed);
        central.extend(central_entry(name, offset, compressed.len(), json.len()));
    }
    let central_offset = zip.len() as u32;
    let central_len = central.len() as u32;
    zip.extend(central);
    zip.extend_from_slice(&END_OF_CENTRAL_DIRECTORY.to_le_bytes());
    zip.extend_from_slice(&[0u8; 4]);
    zip.extend_from_slice(&(pages.len() as u16).to_le_bytes());
    zip.extend_from_slice(&(pages.len() as u16).to_le_bytes());
    zip.extend_from_slice(&central_len.to_le_bytes());
    zip.extend_from_slice(&central_offset.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip
}

fn zip_header(signature: u32, name: &str, compressed_len: usize, json_len: usize) -> Vec<u8> {
    let mut h = Vec::new();
    h.extend_from_slice(&signature.to_le_bytes());
    h.extend_from_slice(&20u16.to_le_bytes());
    h.extend_from_slice(&2u16.to_le_bytes());
    h.extend_from_slice(&METHOD_DEFLATE.to_le_bytes());
    h.extend_from_slice(&[0u8; 4]);
    h.extend_from_slice(&0u32.to_le_bytes());
    h.extend_from_slice(&(compressed_len as u32).to_le_bytes());
    h.extend_from_slice(&(json_len as u32).to_le_bytes());
    h.extend_from_slice(&(name.len() as u16).to_le_bytes());
    h.extend_from_slice(&0u16.to_le_bytes());
    h
}

fn central_entry(name: &str, offset: u32, compressed_len: usize, json_len: usize) -> Vec<u8> {
    let mut entry = vec![];
    entry.extend_from_slice(&CENTRAL_DIRECTORY.to_le_bytes());
    entry.extend_from_slice(&20u16.to_le_bytes());
    entry.extend(zip_header(0, name, compressed_len, json_len)[4..].iter());
    entry.extend_from_slice(&[0u8; 6]);
    entry.extend_from_slice(&0u32.to_le_bytes());
    entry.extend_from_slice(&offset.to_le_bytes());
    entry.extend_from_slice(name.as_bytes());
    entry
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn page(ids: std::ops::Range<u64>) -> Value {
        let items: Vec<Value> = ids.map(|id| json!({ "id": id, "texto": "sintético" })).collect();
        json!({ "count": items.len(), "items": items })
    }

    #[test]
    fn scans_every_item_of_every_page_and_hashes_the_whole_file() {
        let zip = build_test_zip(&[
            ("X-D-2026-12-02_1.json", page(0..3)),
            ("X-D-2026-12-02_2.json", page(3..5)),
        ]);
        let mut ids = Vec::new();

        let stats = scan(zip.as_slice(), |item| ids.push(item["id"].as_u64().unwrap())).expect("scanned");

        assert_eq!(ids, [0, 1, 2, 3, 4]);
        assert_eq!(stats.entries, 2);
        assert_eq!(stats.items, 5);
        assert_eq!(stats.bytes, zip.len() as u64);
        assert_eq!(stats.sha256, hex::encode(Sha256::digest(&zip)));
    }

    #[test]
    fn reads_byte_by_byte_streams() {
        struct OneByte<'a>(&'a [u8]);
        impl Read for OneByte<'_> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                if self.0.is_empty() || buf.is_empty() {
                    return Ok(0);
                }
                buf[0] = self.0[0];
                self.0 = &self.0[1..];
                Ok(1)
            }
        }
        let zip = build_test_zip(&[("X-D-2026-12-02_1.json", page(0..2))]);

        let stats = scan(OneByte(&zip), |_| {}).expect("scanned");

        assert_eq!(stats.items, 2);
        assert_eq!(stats.sha256, hex::encode(Sha256::digest(&zip)));
    }

    #[test]
    fn refuses_what_it_cannot_stream_safely() {
        assert_eq!(scan(&b"not a zip at all"[..], |_| {}), Err(CadernoError::NotAZip));
        assert_eq!(scan(&b""[..], |_| {}), Err(CadernoError::NotAZip));

        let mut with_descriptor = build_test_zip(&[("a.json", page(0..1))]);
        with_descriptor[6] |= 0x08;
        assert_eq!(
            scan(with_descriptor.as_slice(), |_| {}),
            Err(CadernoError::DataDescriptorUnsupported)
        );

        let mut huge = build_test_zip(&[("a.json", page(0..1))]);
        huge[22..26].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(scan(huge.as_slice(), |_| {}), Err(CadernoError::Zip64Unsupported));

        let mut truncated = build_test_zip(&[("a.json", page(0..50))]);
        truncated.truncate(60);
        assert!(scan(truncated.as_slice(), |_| {}).is_err());
    }

    #[test]
    fn parses_metadata_with_and_without_a_file() {
        let full = CadernoMeta::parse(&json!({
            "status": "Processado", "versao": 2, "total_comunicacoes": 3041, "numero_paginas": 4,
            "tamanho_bytes": 2671046, "hash": "C5AA2A8240346F62D307AFDEF08829E7F3DD9CD7E151A376EA5305F12834D9AC",
            "url": "https://example.invalid/caderno.zip"
        }));
        assert!(full.has_file());
        assert_eq!(full.version, 2);
        assert_eq!(full.size_bytes, Some(2_671_046));
        assert_eq!(
            full.sha256.as_deref(),
            Some("c5aa2a8240346f62d307afdef08829e7f3dd9cd7e151a376ea5305f12834d9ac")
        );

        let empty = CadernoMeta::parse(&json!({
            "status": "Sem comunicações", "versao": 1, "total_comunicacoes": 0, "tamanho_bytes": "", "hash": "", "url": ""
        }));
        assert!(!empty.has_file());
        assert_eq!(empty.size_bytes, None);
        assert_eq!(empty.sha256, None);
    }
}
