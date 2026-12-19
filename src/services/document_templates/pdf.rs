//! Minimal, deterministic PDF writer for generated drafts (ADR 0066).
//!
//! Output is a PDF 1.4 file with the standard Helvetica and Helvetica-Bold fonts, WinAnsi encoding, A4 pages, and
//! plain text only. It has no images, scripts, links, forms, embedded files, or metadata, so the drafts carry no
//! author or machine data. Text is word-wrapped and escaped, so user values cannot inject PDF syntax.

const PAGE_WIDTH: u32 = 595;
const PAGE_HEIGHT: u32 = 842;
const MARGIN: i32 = 72;
const FONT_SIZE: i32 = 11;
const LEADING: i32 = 15;
const WRAP_COLUMNS: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub bold: bool,
    pub text: String,
}

/// Lays out paragraphs as wrapped lines. An empty paragraph becomes one blank line.
pub fn layout(title: &str, body: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for raw in wrap(title, WRAP_COLUMNS) {
        lines.push(Line { bold: true, text: raw });
    }
    lines.push(Line {
        bold: false,
        text: String::new(),
    });
    for paragraph in body.split('\n') {
        if paragraph.trim().is_empty() {
            lines.push(Line {
                bold: false,
                text: String::new(),
            });
            continue;
        }
        for raw in wrap(paragraph, WRAP_COLUMNS) {
            lines.push(Line { bold: false, text: raw });
        }
    }
    lines
}

fn wrap(text: &str, columns: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let word_len = word.chars().count();
        let current_len = current.chars().count();
        if !current.is_empty() && current_len + 1 + word_len > columns {
            out.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        // A single word longer than a line is hard-cut so the page never overflows.
        if word_len > columns {
            hard_cut(word, columns, &mut current, &mut out);
            continue;
        }
        current.push_str(word);
    }
    if !current.is_empty() || out.is_empty() {
        out.push(current);
    }
    out
}

fn hard_cut(word: &str, columns: usize, current: &mut String, out: &mut Vec<String>) {
    for chunk in word.chars().collect::<Vec<_>>().chunks(columns) {
        if !current.is_empty() {
            out.push(std::mem::take(current));
        }
        out.push(chunk.iter().collect());
    }
}

/// Renders the lines to PDF bytes.
pub fn render(lines: &[Line]) -> Vec<u8> {
    let objects = build_objects(&paginate(lines));
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_at = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// Object numbering: 1 catalog, 2 pages tree, 3 regular font, 4 bold font, then one page and one content stream per
/// page.
fn build_objects(pages: &[&[Line]]) -> Vec<Vec<u8>> {
    let page_count = pages.len();
    let mut objects: Vec<Vec<u8>> = Vec::with_capacity(4 + page_count * 2);
    let kids: Vec<String> = (0..page_count).map(|i| format!("{} 0 R", 5 + i * 2)).collect();

    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), page_count).into_bytes());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());

    for (index, page) in pages.iter().enumerate() {
        let content_id = 6 + index * 2;
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_WIDTH} {PAGE_HEIGHT}] \
                 /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
        let stream = page_stream(page);
        let mut object = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
        object.extend_from_slice(&stream);
        object.extend_from_slice(b"\nendstream");
        objects.push(object);
    }
    objects
}

fn paginate(lines: &[Line]) -> Vec<&[Line]> {
    let per_page = ((PAGE_HEIGHT as i32 - 2 * MARGIN) / LEADING).max(1) as usize;
    if lines.is_empty() {
        return vec![&lines[0..0]];
    }
    lines.chunks(per_page).collect()
}

fn page_stream(lines: &[Line]) -> Vec<u8> {
    let mut stream = String::new();
    let mut y = PAGE_HEIGHT as i32 - MARGIN;
    for line in lines {
        let font = if line.bold { "F2" } else { "F1" };
        stream.push_str(&format!(
            "BT /{font} {FONT_SIZE} Tf 1 0 0 1 {MARGIN} {y} Tm ({}) Tj ET\n",
            pdf_string(&line.text)
        ));
        y -= LEADING;
    }
    stream.into_bytes()
}

/// Encodes text as a PDF literal string body in WinAnsi, escaping delimiters and dropping control characters.
pub fn pdf_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let byte = winansi(c);
        match byte {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(byte as char);
            }
            0x20..=0x7E => out.push(byte as char),
            _ => {
                // Non-printable bytes are written as octal escapes so the stream stays 7-bit clean.
                out.push_str(&format!("\\{byte:03o}"));
            }
        }
    }
    out
}

/// Maps a character to its WinAnsi (CP1252) byte. Characters outside the set become `?`.
fn winansi(c: char) -> u8 {
    match c {
        '\u{20AC}' => 0x80,
        '\u{201A}' => 0x82,
        '\u{0192}' => 0x83,
        '\u{201E}' => 0x84,
        '\u{2026}' => 0x85,
        '\u{2020}' => 0x86,
        '\u{2021}' => 0x87,
        '\u{02C6}' => 0x88,
        '\u{2030}' => 0x89,
        '\u{0160}' => 0x8A,
        '\u{2039}' => 0x8B,
        '\u{0152}' => 0x8C,
        '\u{017D}' => 0x8E,
        '\u{2018}' => 0x91,
        '\u{2019}' => 0x92,
        '\u{201C}' => 0x93,
        '\u{201D}' => 0x94,
        '\u{2022}' => 0x95,
        '\u{2013}' => 0x96,
        '\u{2014}' => 0x97,
        '\u{02DC}' => 0x98,
        '\u{2122}' => 0x99,
        '\u{0161}' => 0x9A,
        '\u{203A}' => 0x9B,
        '\u{0153}' => 0x9C,
        '\u{017E}' => 0x9E,
        '\u{0178}' => 0x9F,
        c if (c as u32) < 0x80 => {
            if c.is_control() {
                b' '
            } else {
                c as u8
            }
        }
        c if (0xA0..=0xFF).contains(&(c as u32)) => c as u8,
        _ => b'?',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_is_a_pdf_with_xref_and_eof() {
        let bytes = render(&layout("Minuta", "Olá, mundo."));
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        assert!(bytes.windows(4).any(|w| w == b"xref"));
    }

    #[test]
    fn escapes_pdf_delimiters_and_maps_latin_text() {
        assert_eq!(pdf_string("a(b)c\\d"), "a\\(b\\)c\\\\d");
        assert_eq!(pdf_string("ção €"), "\\347\\343o \\200");
        assert_eq!(winansi('ã'), 0xE3);
        assert_eq!(winansi('€'), 0x80);
        assert_eq!(winansi('😀'), b'?');
    }

    #[test]
    fn injected_pdf_syntax_stays_literal() {
        let lines = layout("T", ") Tj (injected");
        let stream = page_stream(&lines[2..3]);
        let text = String::from_utf8(stream).unwrap();
        assert!(text.contains("\\) Tj \\(injected"));
    }

    #[test]
    fn wraps_long_paragraphs_and_paginates() {
        let body = "palavra ".repeat(2000);
        let lines = layout("Título", &body);
        assert!(lines.iter().all(|l| l.text.chars().count() <= WRAP_COLUMNS));
        assert!(paginate(&lines).len() > 1);
    }

    #[test]
    fn hard_cuts_overlong_words() {
        let lines = layout("T", &"x".repeat(300));
        assert!(lines.iter().all(|l| l.text.chars().count() <= WRAP_COLUMNS));
    }
}
