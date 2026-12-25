use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;

use super::{PdfText, read, read_within};

/// Drafts are indexed for search from the PDF itself, so every word the Worker writes must come back.
/// The engine draws a page's footer before its body, and the text comes back in drawing order.
#[test]
fn reads_a_file_made_by_the_pdf_worker() {
    let file = include_bytes!("../../pdf/sample.pdf");
    let PdfText::Text(text) = read(file) else {
        panic!("no text");
    };
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(
        words,
        "Página 1 de 1 EXCELENTÍSSIMO JUÍZO A autora, já qualificada, dá em fiança — “sob confissão” — o ofício \
         nº 12, § 2º: R$ 1.234,56 & <script>alert('x')</script> à Łódź, às 14h30."
    );
}

/// Builds a PDF from its objects, numbered from 1; object 1 is the catalogue.
fn pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    for (index, object) in objects.iter().enumerate() {
        out.extend(format!("{} 0 obj\n", index + 1).into_bytes());
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    out.extend(b"trailer\n<< /Root 1 0 R >>\n%%EOF\n");
    out
}

fn stream(entries: &str, data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).unwrap();
    let packed = encoder.finish().unwrap();
    let mut out = format!(
        "<< {entries} /Filter /FlateDecode /Length {} >>\nstream\n",
        packed.len()
    )
    .into_bytes();
    out.extend(packed);
    out.extend(b"\nendstream");
    out
}

/// One page whose fonts are `/F1` (object 5) and whose contents are `content`; `extra` starts at object 6.
fn page(resources: &str, font: Vec<u8>, content: &str, extra: &[Vec<u8>]) -> Vec<u8> {
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [3 0 R] /Count 1 /Resources << /Font << /F1 5 0 R >> {resources} >> >>").into(),
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
        stream("", content.as_bytes()),
        font,
    ];
    objects.extend_from_slice(extra);
    pdf(&objects)
}

fn text(bytes: &[u8]) -> String {
    match read(bytes) {
        PdfText::Text(text) => text.trim().to_string(),
        other => panic!("expected text, got {other:?}"),
    }
}

fn plain_font() -> Vec<u8> {
    b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec()
}

fn glyph_font() -> Vec<u8> {
    b"<< /Type /Font /Subtype /Type0 /Encoding /Identity-H /DescendantFonts [6 0 R] /ToUnicode 7 0 R >>".to_vec()
}

/// Codes 1 to 5 are `a`, `ç`, `ã`, `o`, and the ligature `fi`; each is half an em wide.
fn glyph_objects() -> Vec<Vec<u8>> {
    let table = "begincmap 1 begincodespacerange <0000> <FFFF> endcodespacerange \
        2 beginbfchar <0001> <0061> <0005> <FB01> endbfchar \
        2 beginbfrange <0002> <0002> <00E7> <0003> <0004> [<00E3> <006F>] endbfrange endcmap";
    vec![
        b"<< /Type /Font /DW 500 /W [1 [500 500] 3 5 500] >>".to_vec(),
        stream("", table.as_bytes()),
    ]
}

#[test]
fn reads_glyph_codes_through_the_unicode_table() {
    let content = "BT /F1 10 Tf 1 0 0 1 50 700 Tm <00010002> Tj 10 0 Td <00030004> Tj ET";
    let file = page("", glyph_font(), content, &glyph_objects());
    assert_eq!(text(&file), "ação");
}

#[test]
fn keeps_kerned_words_whole_and_finds_unwritten_spaces() {
    let content = "BT /F1 10 Tf 50 700 Td [<0001> 40 <0002> -30 <0003> <0004> -300 <0005>] TJ 0 -12 Td <0001> Tj ET";
    let file = page("", glyph_font(), content, &glyph_objects());
    assert_eq!(text(&file), "ação fi\na");
}

#[test]
fn reads_octal_escapes_of_plain_fonts() {
    let content = r"BT /F1 11 Tf 1 0 0 1 72 770 Tm (Procura\347\343o \(c\363pia\) R$ 10) Tj ET";
    assert_eq!(text(&page("", plain_font(), content, &[])), "Procuração (cópia) R$ 10");
}

#[test]
fn separates_words_placed_one_by_one_without_widths() {
    let content = "BT /F1 11 Tf 72 700 Td (Contrato) Tj 60 0 Td (social) Tj ET";
    assert_eq!(text(&page("", plain_font(), content, &[])), "Contrato social");
}

#[test]
fn reads_fonts_kept_in_object_streams() {
    let packed = "6 0 << /DW 500 >>";
    let first = packed.find("<<").unwrap();
    let content = "BT /F1 10 Tf <00010002> Tj ET";
    let mut objects = glyph_objects();
    objects[0] = stream(&format!("/Type /ObjStm /N 1 /First {first}"), packed.as_bytes());
    let table = objects.remove(1);
    let font = b"<< /Subtype /Type0 /DescendantFonts [6 0 R] /ToUnicode 7 0 R >>".to_vec();
    let mut file = page("", font, content, &[]);
    file.truncate(file.len() - b"trailer\n<< /Root 1 0 R >>\n%%EOF\n".len());
    for (id, object) in [(7, &table), (8, &objects[0])] {
        file.extend(format!("{id} 0 obj\n").into_bytes());
        file.extend(object);
        file.extend(b"\nendobj\n");
    }
    file.extend(b"trailer\n<< /Root 1 0 R >>\n%%EOF\n");
    assert_eq!(text(&file), "aç");
}

#[test]
fn reads_forms_and_stops_at_forms_that_draw_themselves() {
    let form = stream("/Subtype /Form", b"BT /F1 10 Tf (Timbre) Tj ET /X1 Do");
    let file = page("/XObject << /X1 6 0 R >>", plain_font(), "/X1 Do", &[form]);
    assert!(text(&file).starts_with("Timbre"));
}

#[test]
fn text_without_unicode_values_is_unreadable() {
    let font = b"<< /Subtype /Type0 /DescendantFonts [6 0 R] >>".to_vec();
    let file = page("", font, "BT /F1 10 Tf <00010002> Tj ET", &glyph_objects()[..1]);
    assert_eq!(read(&file), PdfText::Unreadable);
}

#[test]
fn a_scan_with_a_court_stamp_is_left_for_transcription() {
    let stamp = "BT /F1 8 Tf (Documento assinado digitalmente) Tj ET";
    let picture = stream("/Subtype /Image /Width 1 /Height 1", b"\0");
    let draw = |size: &str| {
        let content = format!("q {size} 0 0 cm /X1 Do Q {stamp}");
        read(&page(
            "/XObject << /X1 6 0 R >>",
            plain_font(),
            &content,
            std::slice::from_ref(&picture),
        ))
    };
    assert_eq!(draw("595 0 0 842"), PdfText::Unreadable);
    assert!(matches!(draw("120 0 0 60"), PdfText::Text(_)), "a logo is not a scan");
}

#[test]
fn files_without_pages_are_reported() {
    assert_eq!(read(b"%PDF-1.4\n1 0 obj\n<< >>\nendobj\n"), PdfText::NoPages);
    assert_eq!(read(b""), PdfText::NoPages);
}

/// Uploads are untrusted: no cut or flipped byte may panic or hang.
#[test]
fn damaged_files_never_panic() {
    let content = "q 1 0 0 1 0 0 cm BT /F1 10 Tf 50 700 Td [<0001> -300 <0002>] TJ T* (a\\101) ' ET Q /X1 Do";
    let mut objects = glyph_objects();
    objects.push(stream("/Subtype /Form", b"BT /F1 10 Tf <0001> Tj ET"));
    let file = page("/XObject << /X1 8 0 R >>", glyph_font(), content, &objects);
    for end in 0..file.len() {
        read(&file[..end]);
    }
    for at in 0..file.len() {
        for byte in [0, b'<', b'(', b'9', b'/', 0xFF] {
            let mut damaged = file.clone();
            damaged[at] = byte;
            read(&damaged);
        }
    }
}

#[test]
fn encrypted_files_are_left_for_transcription() {
    let file = b"%PDF-1.5\n1 0 obj\n<< /Type /XRef /Root 2 0 R /Encrypt 3 0 R >>\nendobj\n";
    assert_eq!(read(file), PdfText::Unreadable);
}

/// One short line declares a full table; repeating it must not exhaust memory.
#[test]
fn declared_sizes_are_bounded() {
    let table = "1 beginbfrange <0000> <FFFF> <0000> endbfrange ".repeat(500);
    let mut objects = glyph_objects();
    objects[0] = b"<< /DW 500 /W [0 65535 500 0 4000000000 500] >>".to_vec();
    objects[1] = stream("", table.as_bytes());
    let file = page("", glyph_font(), "BT /F1 10 Tf <00610062> Tj ET", &objects);
    assert_eq!(text(&file), "ab");
}

/// Seven full tables fit in the limit for the whole file, so the ninth font has no text.
#[test]
fn font_tables_share_one_limit() {
    let codes = |font| match font {
        1 => "0061".repeat(40),
        9 => "007A".to_string(),
        _ => String::new(),
    };
    let shown = (1..=9).map(|font| format!("/F{font} 10 Tf <{}> Tj ", codes(font)));
    let content = format!("BT {} ET", shown.collect::<String>());
    let fonts = (1..=9)
        .map(|font| format!("/F{font} {} 0 R ", font + 5))
        .collect::<String>();
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Kids [3 0 R] /Resources << /Font << {fonts} >> >> >>").into(),
        b"<< /Type /Page /Contents 4 0 R >>".to_vec(),
        stream("", content.as_bytes()),
        stream("", b"1 beginbfrange <0000> <FFFF> <0000> endbfrange"),
    ];
    objects.extend((1..=9).map(|_| b"<< /Subtype /Type0 /ToUnicode 5 0 R >>".to_vec()));
    assert_eq!(text(&pdf(&objects)), "a".repeat(40));
}

/// Reading stops at an operator with more operands than any real one has.
#[test]
fn operands_are_bounded() {
    let file = |names: usize| {
        let content = format!("{} n BT /F1 10 Tf (a) Tj ET", "/".repeat(names));
        read(&page("", plain_font(), &content, &[]))
    };
    assert_eq!(file(10), PdfText::Text("a\n".to_string()));
    assert_eq!(file(100_001), PdfText::Unreadable);
}

#[test]
fn font_codes_past_the_last_one_are_ignored() {
    let simple = b"<< /Subtype /TrueType /FirstChar 4294967295 /Widths [500 500] >>".to_vec();
    assert_eq!(text(&page("", simple, "BT /F1 10 Tf (a) Tj ET", &[])), "a");
    let mut objects = glyph_objects();
    objects[0] = b"<< /W [4294967295 [500 500] 4294967295 4294967295 500] >>".to_vec();
    assert_eq!(
        text(&page("", glyph_font(), "BT /F1 10 Tf <0001> Tj ET", &objects)),
        "a"
    );
}

/// Without the limits, each of these small files keeps the reader busy for minutes or hours.
#[test]
fn repeated_searches_are_bounded() {
    let mut headerless = b"%PDF-1.4\n1 0 obj\n".to_vec();
    headerless.extend(b"stream\nendstream ".repeat(200_000));
    assert_eq!(read(&headerless), PdfText::NoPages);

    let draw = |extra: &[Vec<u8>]| {
        let content = "/X1 Do ".repeat(20_000);
        read_within(
            &page("/XObject << /X1 6 0 R >>", plain_font(), &content, extra),
            10_000_000,
        )
    };
    let mut endless = b"<< /Subtype /Form >>\nstream\n".to_vec();
    endless.extend(b"x".repeat(1_000_000));
    assert_eq!(draw(&[endless]), PdfText::Unreadable);

    let form = b"<< /Subtype /Form /Length 7 0 R >>\nstream\nq Q q\nendstream".to_vec();
    let mut length = b"5 ".to_vec();
    length.extend(b"1".repeat(1_000_000));
    assert_eq!(draw(&[form, length]), PdfText::Unreadable);
}
