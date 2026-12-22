use std::io::Read;

use flate2::read::{DeflateDecoder, ZlibDecoder};
use xmlparser::{Token, Tokenizer};

use super::pdf_text::{self, PdfText};

const MAX_EXTRACTED_BYTES: usize = 16 * 1024 * 1024;

/// Extracts indexable plain text from supported document MIME types.
///
/// Supports text-based PDFs, DOCX, and plain text. Scanned/image-only files
/// return `None` so multimodal/OCR ingestion (#57) can handle them later.
pub fn extract_text(mime_type: &str, bytes: &[u8]) -> Option<String> {
    let text = match mime_type.trim().to_ascii_lowercase().as_str() {
        "text/plain" => extract_txt(bytes),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => extract_docx(bytes),
        "application/pdf" => extract_pdf(bytes),
        _ => None,
    }?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn extract_txt(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_EXTRACTED_BYTES {
        return None;
    }
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// Extracts `word/document.xml` text from a DOCX ZIP archive (stored or deflate).
fn extract_docx(bytes: &[u8]) -> Option<String> {
    let xml_bytes = read_zip_entry(bytes, b"word/document.xml")?;
    let xml = std::str::from_utf8(&xml_bytes).ok()?;

    let mut out = String::new();
    let mut in_text = false;
    for token in Tokenizer::from(xml) {
        let Ok(token) = token else {
            break;
        };
        push_docx_token(token, &mut out, &mut in_text);
    }
    (!out.trim().is_empty()).then_some(out)
}

fn push_docx_token(token: Token<'_>, out: &mut String, in_text: &mut bool) {
    match token {
        Token::ElementStart { local, .. } => {
            let name = local.as_str();
            *in_text = name == "t";
            if name == "tab" {
                out.push('\t');
            } else if name == "br" || name == "cr" {
                out.push('\n');
            }
        }
        Token::ElementEnd {
            end: xmlparser::ElementEnd::Close(_, local),
            ..
        } => {
            let name = local.as_str();
            if name == "t" {
                *in_text = false;
            } else if name == "p" && !out.ends_with('\n') {
                out.push('\n');
            }
        }
        Token::Text { text } if *in_text => out.push_str(text.as_str()),
        _ => {}
    }
}

fn read_zip_entry(bytes: &[u8], target_name: &[u8]) -> Option<Vec<u8>> {
    // Prefer the Central Directory (`PK\x05\x06` -> `PK\x01\x02`) so data-descriptor entries
    // where the local header has `comp_size == 0` (Word, LibreOffice, Google Docs) work.
    if let Some(entry) = read_zip_entry_from_central_dir(bytes, target_name) {
        return Some(entry);
    }
    read_zip_entry_from_local_headers(bytes, target_name)
}

/// Fallback: scan local file headers (`PK\x03\x04`).
fn read_zip_entry_from_local_headers(bytes: &[u8], target_name: &[u8]) -> Option<Vec<u8>> {
    let mut pos = 0;
    while pos + 30 <= bytes.len() {
        if &bytes[pos..pos + 4] != b"PK\x03\x04" {
            break;
        }
        let method = le16(bytes, pos + 8) as u16;
        let comp_size = le32(bytes, pos + 18);
        let name_len = le16(bytes, pos + 26);
        let extra_len = le16(bytes, pos + 28);

        let name_start = pos + 30;
        let data_start = name_start.checked_add(name_len)?.checked_add(extra_len)?;
        if data_start > bytes.len() {
            return None;
        }
        let name = &bytes[name_start..name_start + name_len];
        let data_end = data_start.checked_add(comp_size)?;
        if data_end > bytes.len() {
            return None;
        }
        if name == target_name {
            return decompress_zip_entry(method, &bytes[data_start..data_end]);
        }
        pos = data_end;
    }
    None
}

fn le16(bytes: &[u8], pos: usize) -> usize {
    u16::from_le_bytes([bytes[pos], bytes[pos + 1]]) as usize
}

fn le32(bytes: &[u8], pos: usize) -> usize {
    u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize
}

/// Locates the Central Directory via the End Of Central Directory record: `(offset, end)`.
fn central_dir_bounds(bytes: &[u8]) -> Option<(usize, usize)> {
    let min_eocd = 22_usize;
    if bytes.len() < min_eocd {
        return None;
    }
    let search_start = bytes.len().saturating_sub(65_557);
    let eocd_rel = bytes[search_start..].windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let eocd = search_start + eocd_rel;
    if eocd + min_eocd > bytes.len() {
        return None;
    }
    let cd_offset = le32(bytes, eocd + 16);
    let cd_end = cd_offset.checked_add(le32(bytes, eocd + 12))?;
    (cd_end <= eocd).then_some((cd_offset, cd_end))
}

fn read_zip_entry_from_central_dir(bytes: &[u8], target_name: &[u8]) -> Option<Vec<u8>> {
    let (cd_offset, cd_end) = central_dir_bounds(bytes)?;
    let mut pos = cd_offset;
    while pos + 46 <= cd_end {
        if &bytes[pos..pos + 4] != b"PK\x01\x02" {
            break;
        }
        let name_len = le16(bytes, pos + 28);
        let name_start = pos + 46;
        let next_pos = name_start
            .checked_add(name_len)?
            .checked_add(le16(bytes, pos + 30))?
            .checked_add(le16(bytes, pos + 32))?;
        if next_pos > cd_end {
            return None;
        }
        if &bytes[name_start..name_start + name_len] == target_name {
            let method = le16(bytes, pos + 10) as u16;
            return read_local_entry(bytes, le32(bytes, pos + 42), method, le32(bytes, pos + 20));
        }
        pos = next_pos;
    }
    None
}

/// Reads the entry data behind a local file header using the Central Directory's sizes.
fn read_local_entry(bytes: &[u8], local_offset: usize, method: u16, comp_size: usize) -> Option<Vec<u8>> {
    if local_offset + 30 > bytes.len() || &bytes[local_offset..local_offset + 4] != b"PK\x03\x04" {
        return None;
    }
    let data_start = local_offset
        .checked_add(30)?
        .checked_add(le16(bytes, local_offset + 26))?
        .checked_add(le16(bytes, local_offset + 28))?;
    let data_end = data_start.checked_add(comp_size)?;
    if data_end > bytes.len() {
        return None;
    }
    decompress_zip_entry(method, &bytes[data_start..data_end])
}

fn decompress_zip_entry(method: u16, compressed: &[u8]) -> Option<Vec<u8>> {
    match method {
        0 => (compressed.len() <= MAX_EXTRACTED_BYTES).then(|| compressed.to_vec()),
        8 => {
            let mut decoder = DeflateDecoder::new(compressed).take((MAX_EXTRACTED_BYTES + 1) as u64);
            let mut out = Vec::new();
            decoder.read_to_end(&mut out).ok()?;
            (out.len() <= MAX_EXTRACTED_BYTES).then_some(out)
        }
        _ => None,
    }
}

/// Reads the text through the file's fonts. A file without a page tree falls back to its raw text operators.
fn extract_pdf(bytes: &[u8]) -> Option<String> {
    if !bytes.starts_with(b"%PDF-") {
        return None;
    }
    match pdf_text::read(bytes) {
        PdfText::Text(text) => Some(text),
        PdfText::Unreadable => None,
        PdfText::NoPages => scan_pdf_streams(bytes),
    }
}

/// Extracts text operators (`Tj` / `TJ`) from uncompressed or FlateDecode PDF streams.
fn scan_pdf_streams(bytes: &[u8]) -> Option<String> {
    let mut out = String::new();
    let mut pos = 0;
    while let Some(rel_stream) = find_bytes(&bytes[pos..], b"stream") {
        let stream_kw = pos + rel_stream;
        let data_start = match stream_data_start(bytes, stream_kw + 6) {
            Ok(start) => start,
            Err(skip_to) => {
                pos = skip_to;
                continue;
            }
        };
        let Some(rel_end) = find_bytes(&bytes[data_start..], b"endstream") else {
            break;
        };
        let data_end = data_start + rel_end;
        let dict_slice = &bytes[stream_kw.saturating_sub(256)..stream_kw];
        append_stream_text(dict_slice, &bytes[data_start..data_end], &mut out);

        pos = data_end + 9;
        if out.len() >= MAX_EXTRACTED_BYTES {
            break;
        }
    }
    (!out.trim().is_empty()).then_some(out)
}

/// Start of the stream data after `stream\r?\n`; `Err(pos)` is where to resume scanning
/// when the keyword is not followed by a newline.
fn stream_data_start(bytes: &[u8], mut data_start: usize) -> Result<usize, usize> {
    if bytes.get(data_start) == Some(&b'\r') {
        data_start += 1;
    }
    if bytes.get(data_start) == Some(&b'\n') {
        Ok(data_start + 1)
    } else {
        Err(data_start)
    }
}

fn append_stream_text(dict_slice: &[u8], stream_data: &[u8], out: &mut String) {
    if find_bytes(dict_slice, b"/FlateDecode").is_none() {
        if stream_data.len() <= MAX_EXTRACTED_BYTES {
            extract_pdf_text_operators(stream_data, out);
        }
        return;
    }
    let mut decoder = ZlibDecoder::new(stream_data).take((MAX_EXTRACTED_BYTES + 1) as u64);
    let mut decompressed = Vec::new();
    if decoder.read_to_end(&mut decompressed).is_ok() && decompressed.len() <= MAX_EXTRACTED_BYTES {
        extract_pdf_text_operators(&decompressed, out);
    }
}

fn extract_pdf_text_operators(stream: &[u8], out: &mut String) {
    let mut i = 0;
    let mut in_text_block = false;
    while i < stream.len() {
        if stream[i..].starts_with(b"BT") && is_pdf_delim(stream, i, 2) {
            in_text_block = true;
            i += 2;
        } else if stream[i..].starts_with(b"ET") && is_pdf_delim(stream, i, 2) {
            in_text_block = false;
            end_text_line(out);
            i += 2;
        } else if in_text_block && stream[i] == b'(' {
            let (text, next_i) = read_pdf_literal_string(stream, i + 1);
            push_text_run(out, &text);
            i = next_i;
        } else {
            i += 1;
        }
    }
}

fn end_text_line(out: &mut String) {
    if !out.ends_with('\n') && !out.is_empty() {
        out.push('\n');
    }
}

fn push_text_run(out: &mut String, text: &str) {
    if text.is_empty() {
        return;
    }
    if !out.is_empty() && !out.ends_with([' ', '\n', '\t']) {
        out.push(' ');
    }
    out.push_str(text);
}

fn read_pdf_literal_string(bytes: &[u8], mut i: usize) -> (String, usize) {
    let mut out = Vec::new();
    let mut depth = 1_usize;
    while i < bytes.len() && depth > 0 {
        let ch = bytes[i];
        i += 1;
        match ch {
            b'\\' if i < bytes.len() => {
                out.push(unescape_pdf(bytes[i]));
                i += 1;
            }
            b'(' => {
                depth += 1;
                out.push(ch);
            }
            b')' => {
                depth -= 1;
                out.extend((depth > 0).then_some(ch));
            }
            _ => out.push(ch),
        }
    }
    (String::from_utf8_lossy(&out).into_owned(), i)
}

fn unescape_pdf(next: u8) -> u8 {
    match next {
        b'n' => b'\n',
        b'r' => b'\r',
        b't' => b'\t',
        other => other,
    }
}

fn is_pdf_delim(bytes: &[u8], pos: usize, len: usize) -> bool {
    let before_ok = pos == 0 || bytes[pos - 1].is_ascii_whitespace();
    let after_ok = pos + len >= bytes.len() || bytes[pos + len].is_ascii_whitespace();
    before_ok && after_ok
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_plain_text_and_skips_images() {
        assert_eq!(
            extract_text("text/plain", b"  Contrato social  "),
            Some("Contrato social".into())
        );
        assert_eq!(extract_text("image/png", b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(extract_text("image/jpeg", &[0xff, 0xd8, 0xff]), None);
    }

    #[test]
    fn extracts_uncompressed_pdf_text_and_skips_image_only_pdf() {
        let text_pdf =
            b"%PDF-1.4\n1 0 obj\n<< /Length 44 >>\nstream\nBT /F1 12 Tf (Peticao inicial) Tj ET\nendstream\nendobj\n";
        assert_eq!(
            extract_text("application/pdf", text_pdf),
            Some("Peticao inicial".into())
        );

        let scanned_pdf = b"%PDF-1.4\n1 0 obj\n<< /Length 12 >>\nstream\n\x00\x01\x02\x03\nendstream\nendobj\n";
        assert_eq!(extract_text("application/pdf", scanned_pdf), None);
    }

    /// Local header with flag bit 3 (data descriptor) and `comp_size = 0`, then the entry data and descriptor.
    fn zip_local_entry(name: &[u8], xml: &[u8]) -> Vec<u8> {
        let comp_size = xml.len() as u32;
        let mut zip = Vec::new();
        zip.extend_from_slice(b"PK\x03\x04");
        zip.extend_from_slice(&20u16.to_le_bytes()); // version
        zip.extend_from_slice(&0x0008u16.to_le_bytes()); // bit 3: data descriptor
        zip.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        zip.extend_from_slice(&0u32.to_le_bytes()); // mod time/date
        zip.extend_from_slice(&0u32.to_le_bytes()); // crc32 in descriptor
        zip.extend_from_slice(&0u32.to_le_bytes()); // comp_size = 0 in local header
        zip.extend_from_slice(&0u32.to_le_bytes()); // uncomp_size = 0 in local header
        zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // extra len
        zip.extend_from_slice(name);
        zip.extend_from_slice(xml);
        zip.extend_from_slice(b"PK\x07\x08");
        zip.extend_from_slice(&0u32.to_le_bytes());
        zip.extend_from_slice(&comp_size.to_le_bytes());
        zip.extend_from_slice(&comp_size.to_le_bytes());
        zip
    }

    /// Central directory header with the true `comp_size` and local header offset 0.
    fn zip_central_entry(name: &[u8], comp_size: u32) -> Vec<u8> {
        let mut zip = Vec::new();
        zip.extend_from_slice(b"PK\x01\x02");
        zip.extend_from_slice(&20u16.to_le_bytes());
        zip.extend_from_slice(&20u16.to_le_bytes());
        zip.extend_from_slice(&0x0008u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u32.to_le_bytes());
        zip.extend_from_slice(&0u32.to_le_bytes());
        zip.extend_from_slice(&comp_size.to_le_bytes());
        zip.extend_from_slice(&comp_size.to_le_bytes());
        zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u32.to_le_bytes());
        zip.extend_from_slice(&0u32.to_le_bytes()); // local header offset = 0
        zip.extend_from_slice(name);
        zip
    }

    fn zip_end_of_central_dir(cd_size: u32, cd_offset: u32) -> Vec<u8> {
        let mut zip = Vec::new();
        zip.extend_from_slice(b"PK\x05\x06");
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&1u16.to_le_bytes());
        zip.extend_from_slice(&1u16.to_le_bytes());
        zip.extend_from_slice(&cd_size.to_le_bytes());
        zip.extend_from_slice(&cd_offset.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip
    }

    #[test]
    fn extracts_docx_with_data_descriptor_via_central_directory() {
        let xml =
            b"<w:document><w:body><w:p><w:r><w:t>Clausula de eleicao de foro</w:t></w:r></w:p></w:body></w:document>";
        let name = b"word/document.xml";

        let mut zip = zip_local_entry(name, xml);
        let cd_offset = zip.len() as u32;
        let central = zip_central_entry(name, xml.len() as u32);
        let cd_size = central.len() as u32;
        zip.extend_from_slice(&central);
        zip.extend_from_slice(&zip_end_of_central_dir(cd_size, cd_offset));

        assert_eq!(
            extract_text(
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                &zip
            ),
            Some("Clausula de eleicao de foro".into())
        );
    }
}
