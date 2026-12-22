# ADR 0088: One In-Process PDF Engine (lambda-pdf) and Font-Aware PDF Text

- **Status:** Accepted
- **Date:** 2026-12-22
- **Issue:** [#440](https://github.com/luisfelipeluis49/actaz/issues/440)
- **Related:** [ADR 0066](0066-document-templates-clause-library.md) (drafts, amended here), [ADR 0047](0047-vault.md) (Vault), [ADR 0079](0079-court-filing-automation.md) (court filing)

## Context

ActaZ wrote PDFs in one place: a small hand-made writer for drafts, limited to one font size, Windows-1252 characters,
and plain lines. Client invoices had only a print view, and the NFS-e note and court petitions need real layout and the
archival format PDF/A. [lambda-pdf](https://github.com/luisfelipeluis49/lambda-pdf) (MIT) renders HTML and CSS to PDF in
Rust on top of Skia, without a browser.

## Decision

### 1. One module writes every PDF

`src/services/pdf` is the only caller of `lambda_pdf_rs`. It takes a title and an `Html` value and returns an A4 PDF/A-2b
file with numbered pages.

- **Text cannot become markup.** `Html::markup` accepts only `&'static str`, so markup comes from the code; everything
  else goes through `Html::text`, which escapes it.
- **Unknown characters become `?`.** PDF/A forbids a character without a glyph, and the engine writes one without
  complaint. `Html::text` keeps what the document font can draw. It also drops control, zero-width, and text-direction
  characters, which can disguise what a text says.
- **Limits:** 4 MiB of page source (422), two documents at a time, 15 s waiting and 30 s rendering (503). The permit
  travels with the rendering thread, so a document that runs out of time still counts until its thread ends.
- **Privacy:** rendering runs in this process. The engine's Rust code has no file or network access, and pages carry no
  images or links. The file names ActaZ as its creator and no person. Failures log only a reason, never the engine's
  message, which could quote the document.

### 2. The engine is pinned and never compiled from C++ source

- `lambda_pdf_rs` is pinned by commit. An upgrade is a reviewed change that repeats the PDF/A validation below.
- Skia comes as a prebuilt library, downloaded by `skia-bindings` at build time. Its `no-compile` feature is on, so a
  missing download fails the build instead of compiling Skia, which takes many gigabytes of memory.
- The binary links `libfontconfig` and `libfreetype` dynamically. Build machines need their development packages; servers
  need the libraries. Fonts are embedded in the binary: no system font is used.
- `skia-bindings`, `skia-safe`, and `lambda_pdf_rs` are built with LLVM in dev too. Skia's bindings use link names that
  start with a `\x01` marker, which LLVM strips and Cranelift keeps, so a Cranelift build does not link. The three crates
  build once and kache keeps them. Everything else stays on Cranelift.

### 3. Markup to avoid with engine 0.8.7

Blocks that repeat on every page (`<thead>`, `position: fixed`, a footer without page numbers) are drawn upside down at
75% size: the engine appends them after a page whose scale and flip are still in force. `text-indent` is ignored. A
`nowrap` cell runs over the next column and past the page edge. The module's documentation lists them: tables use a
first row of `<th>` cells instead of `<thead>`, and wide tables have a fixed layout with column widths.

### 4. PDF text is read through the file's fonts

Drafts are indexed for search from the PDF itself. The old extractor read only literal strings, so it could not read the
new files, or most PDFs from Word, LibreOffice, and court systems, which store glyph codes. `src/services/rag/pdf_text`
follows pages, forms, fonts, and `ToUnicode` tables, and uses positions to find word and line breaks.

- More documents are now indexed locally, without being sent to the AI provider for transcription.
- **Scans still go to transcription.** A page where a picture covers at least half an A4 sheet and there is little text
  counts as a scan. When most pages are scans, the text (usually the court's stamp) is not used.
- Uploads are untrusted: no panics and limited recursion. Each file has one budget for bytes parsed, searched, and
  inflated and for dictionary lookups, plus limits on objects, font table entries, operators, operands, and output. A
  test damages every byte of a sample file, and others hold small files built to exhaust memory or time.
- Encrypted files and filters other than Flate are left for transcription, as before.

### 5. Client invoice as PDF

`GET /erp/financeiro/faturamento/{id}/cliente.pdf` uses the same loader as the client view: `finance.view`, 404 for
drafts and other firms, the same masking, and the same record of sealed-case views. Members' names never appear, and
neither do the view's reminders to the firm (register the NFS-e, attach the Simples declaration).

### 6. What it costs, and the way back

Measured on 2026-12-22 with engine 0.8.7:

| What | Before | With the engine |
|---|---|---|
| Development binary (Cranelift, with debug information) | 569 MB | 585 MB |
| CI test job | 6 min 51 s | 9 min 27 s on the first run, without cached crates |
| One short document | — | 42 ms for the first one after start, then about 10 ms |
| 400 paragraphs, PDF/A | — | 80 ms; the test process peaked at 26 MB |

The release build and its binary size come from the Release workflow and are not measured here.

If the engine fails at run time, the request gets a 503 and nothing is stored. If an upgrade or the build stops fitting,
`src/services/pdf` is the only place to change: invoices still have their print view, and the previous draft writer is in
the history of `src/services/document_templates/pdf.rs`.

## Consequences

- **ADR 0066 changes:** drafts are deterministic in content but not byte for byte, because the engine writes a new file
  `/ID` each time. Nothing compares bytes: a repeated request returns the stored document by `request_id`.
- Older drafts keep their files. Their accents, which the old extractor broke, are read correctly when the document is
  indexed again.
- Real output (drafts and invoices, with unsupported characters) was validated as PDF/A-2b with veraPDF. This is a manual
  step, to repeat on every engine upgrade; CI checks only the PDF/A marks and the text.
