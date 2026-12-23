//! Text, number and compression helpers shared by the national and city XML builders (#439, ADR 0086).

use std::io::{Read, Write};

use base64::Engine;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use super::provider::NfseTransportError;

/// Maximum base64-encoded payload accepted from a provider (2 MiB).
pub const MAX_BASE64_PAYLOAD_BYTES: usize = 2 * 1024 * 1024;
/// Maximum uncompressed XML payload accepted after gunzip (4 MiB) to stop gzip bombs.
pub const MAX_UNPACKED_XML_BYTES: usize = 4 * 1024 * 1024;

/// Compresses UTF-8 XML with GZip and encodes as standard Base64 (Sefin Nacional API wire format).
pub fn gzip_base64_encode(xml: &str) -> Result<String, std::io::Error> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(xml.as_bytes())?;
    let compressed = encoder.finish()?;
    Ok(base64::engine::general_purpose::STANDARD.encode(compressed))
}

/// Decodes a Base64-encoded GZip XML payload with strict input and decompressed size caps (L1).
pub fn gzip_base64_decode(encoded: &str) -> Result<String, String> {
    let trimmed = encoded.trim();
    if trimmed.len() > MAX_BASE64_PAYLOAD_BYTES {
        return Err("encoded XML payload exceeds size limit".to_owned());
    }
    let compressed = base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .map_err(|_| "invalid base64 payload".to_owned())?;
    let decoder = GzDecoder::new(compressed.as_slice());
    let mut buf = Vec::new();
    decoder
        .take((MAX_UNPACKED_XML_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|_| "invalid gzip payload".to_owned())?;
    if buf.len() > MAX_UNPACKED_XML_BYTES {
        return Err("decompressed XML payload exceeds size limit".to_owned());
    }
    String::from_utf8(buf).map_err(|_| "XML payload is not valid UTF-8".to_owned())
}

/// Formats integer cents as `TSDec15V2` (e.g. `125000` -> `"1250.00"`).
pub fn format_cents_decimal(cents: i64) -> String {
    let safe = cents.max(0);
    format!("{}.{:02}", safe / 100, safe % 100)
}

/// Formats basis points (e.g. `200` = 2.00%) as `TSDec1V2` (`"2.00"`). Refuses values outside `0..=999` (L2).
pub fn format_bps_rate(bps: i32) -> Result<String, NfseTransportError> {
    if !(0..=999).contains(&bps) {
        return Err(NfseTransportError::Config(
            "ISS rate outside layout TSDec1V2 range (0.00%..=9.99%)".to_owned(),
        ));
    }
    Ok(format!("{}.{:02}", bps / 100, bps % 100))
}

pub(super) fn push_tag(xml: &mut String, name: &str, value: &str) {
    xml.push('<');
    xml.push_str(name);
    xml.push('>');
    xml.push_str(&escape_xml(value));
    xml.push_str("</");
    xml.push_str(name);
    xml.push('>');
}

pub(super) fn digits_only(input: &str) -> String {
    input.chars().filter(char::is_ascii_digit).collect()
}

pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}
