use std::io::Read;

use flate2::read::{DeflateDecoder, ZlibDecoder};
use xmlparser::{Token, Tokenizer};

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
        match token {
            Token::ElementStart { local, .. } => {
                let name = local.as_str();
                in_text = name == "t";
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
                    in_text = false;
                } else if name == "p" && !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            Token::Text { text } if in_text => {
                out.push_str(text.as_str());
            }
            _ => {}
        }
    }
    (!out.trim().is_empty()).then_some(out)
}

fn read_zip_entry(bytes: &[u8], target_name: &[u8]) -> Option<Vec<u8>> {
    // Prefer the Central Directory (`PK\x05\x06` -> `PK\x01\x02`) so data-descriptor entries
    // where the local header has `comp_size == 0` (Word, LibreOffice, Google Docs) work.
    if let Some(entry) = read_zip_entry_from_central_dir(bytes, target_name) {
        return Some(entry);
    }

    // Fallback: scan local file headers (`PK\x03\x04`).
    let mut pos = 0;
    while pos + 30 <= bytes.len() {
        if &bytes[pos..pos + 4] != b"PK\x03\x04" {
            break;
        }
        let method = u16::from_le_bytes([bytes[pos + 8], bytes[pos + 9]]);
        let comp_size =
            u32::from_le_bytes([bytes[pos + 18], bytes[pos + 19], bytes[pos + 20], bytes[pos + 21]]) as usize;
        let name_len = u16::from_le_bytes([bytes[pos + 26], bytes[pos + 27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;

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
        let compressed = &bytes[data_start..data_end];

        if name == target_name {
            return decompress_zip_entry(method, compressed);
        }

        pos = data_end;
    }
    None
}

fn read_zip_entry_from_central_dir(bytes: &[u8], target_name: &[u8]) -> Option<Vec<u8>> {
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

    let cd_size = u32::from_le_bytes([bytes[eocd + 12], bytes[eocd + 13], bytes[eocd + 14], bytes[eocd + 15]]) as usize;
    let cd_offset =
        u32::from_le_bytes([bytes[eocd + 16], bytes[eocd + 17], bytes[eocd + 18], bytes[eocd + 19]]) as usize;
    let cd_end = cd_offset.checked_add(cd_size)?;
    if cd_end > eocd {
        return None;
    }

    let mut pos = cd_offset;
    while pos + 46 <= cd_end {
        if &bytes[pos..pos + 4] != b"PK\x01\x02" {
            break;
        }
        let method = u16::from_le_bytes([bytes[pos + 10], bytes[pos + 11]]);
        let comp_size =
            u32::from_le_bytes([bytes[pos + 20], bytes[pos + 21], bytes[pos + 22], bytes[pos + 23]]) as usize;
        let name_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[pos + 30], bytes[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([bytes[pos + 32], bytes[pos + 33]]) as usize;
        let local_offset =
            u32::from_le_bytes([bytes[pos + 42], bytes[pos + 43], bytes[pos + 44], bytes[pos + 45]]) as usize;

        let name_start = pos + 46;
        let next_pos = name_start
            .checked_add(name_len)?
            .checked_add(extra_len)?
            .checked_add(comment_len)?;
        if next_pos > cd_end {
            return None;
        }

        if &bytes[name_start..name_start + name_len] == target_name {
            if local_offset + 30 > bytes.len() || &bytes[local_offset..local_offset + 4] != b"PK\x03\x04" {
                return None;
            }
            let local_name_len = u16::from_le_bytes([bytes[local_offset + 26], bytes[local_offset + 27]]) as usize;
            let local_extra_len = u16::from_le_bytes([bytes[local_offset + 28], bytes[local_offset + 29]]) as usize;
            let data_start = local_offset
                .checked_add(30)?
                .checked_add(local_name_len)?
                .checked_add(local_extra_len)?;
            let data_end = data_start.checked_add(comp_size)?;
            if data_end > bytes.len() {
                return None;
            }
            return decompress_zip_entry(method, &bytes[data_start..data_end]);
        }

        pos = next_pos;
    }
    None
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

/// Extracts text operators (`Tj` / `TJ`) from uncompressed or FlateDecode PDF streams.
fn extract_pdf(bytes: &[u8]) -> Option<String> {
    if !bytes.starts_with(b"%PDF-") {
        return None;
    }
    let mut out = String::new();
    let mut pos = 0;
    while let Some(rel_stream) = find_bytes(&bytes[pos..], b"stream") {
        let stream_kw = pos + rel_stream;
        let mut data_start = stream_kw + 6;
        if bytes.get(data_start) == Some(&b'\r') {
            data_start += 1;
        }
        if bytes.get(data_start) == Some(&b'\n') {
            data_start += 1;
        } else {
            pos = data_start;
            continue;
        }
        let Some(rel_end) = find_bytes(&bytes[data_start..], b"endstream") else {
            break;
        };
        let data_end = data_start + rel_end;
        let stream_data = &bytes[data_start..data_end];

        let dict_start = stream_kw.saturating_sub(256);
        let dict_slice = &bytes[dict_start..stream_kw];
        let is_flate = find_bytes(dict_slice, b"/FlateDecode").is_some();

        if is_flate {
            let mut decoder = ZlibDecoder::new(stream_data).take((MAX_EXTRACTED_BYTES + 1) as u64);
            let mut decompressed = Vec::new();
            if decoder.read_to_end(&mut decompressed).is_ok() && decompressed.len() <= MAX_EXTRACTED_BYTES {
                extract_pdf_text_operators(&decompressed, &mut out);
            }
        } else if stream_data.len() <= MAX_EXTRACTED_BYTES {
            extract_pdf_text_operators(stream_data, &mut out);
        }

        pos = data_end + 9;
        if out.len() >= MAX_EXTRACTED_BYTES {
            break;
        }
    }

    (!out.trim().is_empty()).then_some(out)
}

fn extract_pdf_text_operators(stream: &[u8], out: &mut String) {
    let mut i = 0;
    let mut in_text_block = false;
    while i < stream.len() {
        if stream[i..].starts_with(b"BT") && is_pdf_delim(stream, i, 2) {
            in_text_block = true;
            i += 2;
            continue;
        }
        if stream[i..].starts_with(b"ET") && is_pdf_delim(stream, i, 2) {
            in_text_block = false;
            if !out.ends_with('\n') && !out.is_empty() {
                out.push('\n');
            }
            i += 2;
            continue;
        }
        if in_text_block && stream[i] == b'(' {
            let (text, next_i) = read_pdf_literal_string(stream, i + 1);
            if !text.is_empty() {
                if !out.is_empty() && !out.ends_with([' ', '\n', '\t']) {
                    out.push(' ');
                }
                out.push_str(&text);
            }
            i = next_i;
            continue;
        }
        i += 1;
    }
}

fn read_pdf_literal_string(bytes: &[u8], mut i: usize) -> (String, usize) {
    let mut out = Vec::new();
    let mut depth = 1_usize;
    while i < bytes.len() && depth > 0 {
        match bytes[i] {
            b'\\' if i + 1 < bytes.len() => {
                let next = bytes[i + 1];
                match next {
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'(' | b')' | b'\\' => out.push(next),
                    _ => out.push(next),
                }
                i += 2;
            }
            b'(' => {
                depth += 1;
                out.push(b'(');
                i += 1;
            }
            b')' => {
                depth -= 1;
                if depth > 0 {
                    out.push(b')');
                }
                i += 1;
            }
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    (String::from_utf8_lossy(&out).into_owned(), i)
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

    #[test]
    fn extracts_docx_with_data_descriptor_via_central_directory() {
        let xml =
            b"<w:document><w:body><w:p><w:r><w:t>Clausula de eleicao de foro</w:t></w:r></w:p></w:body></w:document>";
        let name = b"word/document.xml";
        let comp_size = xml.len() as u32;

        let mut zip = Vec::new();
        // Local file header with flag bit 3 (data descriptor) and comp_size = 0.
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
        // Data descriptor
        zip.extend_from_slice(b"PK\x07\x08");
        zip.extend_from_slice(&0u32.to_le_bytes());
        zip.extend_from_slice(&comp_size.to_le_bytes());
        zip.extend_from_slice(&comp_size.to_le_bytes());

        // Central directory header with true comp_size
        let cd_offset = zip.len() as u32;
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
        let cd_size = (zip.len() as u32) - cd_offset;

        // End of central directory
        zip.extend_from_slice(b"PK\x05\x06");
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&1u16.to_le_bytes());
        zip.extend_from_slice(&1u16.to_le_bytes());
        zip.extend_from_slice(&cd_size.to_le_bytes());
        zip.extend_from_slice(&cd_offset.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());

        assert_eq!(
            extract_text(
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                &zip
            ),
            Some("Clausula de eleicao de foro".into())
        );
    }
}
