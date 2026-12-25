# ADR 0088: One PDF Module, Drawn by a Worker, and Font-Aware PDF Text

- **Status:** Accepted; engine and hosting replaced by the decision of 2026-12-23 (section 8), carried out with blood-pdf
  (section 9). Sections 2, 6 and 7 record the lambda-pdf Worker.
- **Date:** 2026-12-22
- **Issue:** [#440](https://github.com/luisfelipeluis49/actaz/issues/440)
- **Related:** [ADR 0066](0066-document-templates-clause-library.md) (drafts, amended here), [ADR 0047](0047-vault.md) (Vault), [ADR 0079](0079-court-filing-automation.md) (court filing)

## Context

ActaZ wrote PDFs in one place: a small hand-made writer for drafts, limited to one font size, Windows-1252 characters,
and plain lines. Client invoices had only a print view, and the NFS-e note and court petitions need real layout and the
archival format PDF/A. [lambda-pdf](https://github.com/luisfelipeluis49/lambda-pdf) (MIT) renders HTML and CSS to PDF with
Rust and Skia compiled to WebAssembly, without a browser. It is published as `@pdfs/lambda-pdf` and is made for
serverless functions.

## Decision

### 1. One module asks for every PDF

`src/services/pdf` is the only place that makes PDFs. It takes a title and an `Html` value and returns an A4 PDF/A-2b file
with numbered pages.

- **Text cannot become markup.** `Html::markup` accepts only `&'static str`, so markup comes from the code; everything
  else goes through `Html::text`, which escapes it.
- **Unknown characters become `?`.** PDF/A forbids a character without a glyph, and the engine writes one without
  complaint. `Html::text` keeps what the document font can draw. It also drops control, zero-width, and text-direction
  characters, which can disguise what a text says.
- **`PdfRenderer` is the seam.** The app uses `PdfService`, the client of the Worker. Tests inject `FakePdfRenderer`. In
  the test environment nothing is injected by default, and no setting can turn the fake on, so a test file can never
  enter the Vault of a real firm.
- **Drawing happens before the transaction opens.** When it fails, nothing is stored. Afterwards access, the case's
  secrecy level, and the merged data are read again: a draft takes the level of that moment, and is refused with a 409
  when the data on the page changed.

### 2. A Cloudflare Worker draws them

`deploy/cloudflare-pdf` holds the `actaz-pdf` Worker: one route, `POST /render`, around the published package.

- **Why not in the app:** the first version of #440 compiled the engine into the app. That brought Skia, 42 packages,
  two system libraries, and an exception to the rule that development builds never use LLVM. The published package
  needs none of it, and a page that exhausts the engine cannot take the app down.
- **Access:** a shared token, compared in constant time. Without the secret the Worker refuses everything. The app
  sends the token and the document only over `https` (or to this machine), follows no redirect or proxy, and accepts
  only a file that starts as a PDF and has at most 25 MB.
- **Limits:** 512 KiB of page source (422 with a clear message), about 200 pages of text or 2,000 invoice lines. The
  engine needs 140 to 270 bytes of memory per character and a Worker has 128 MB. A document of the allowed size made of
  very many short lines can still go over it and ends in a 503.
- **Failures:** 30 s in all. Within that time, a busy answer (429, 502, 503, 504) is tried three times, because drawing
  changes nothing. Any other failure, or missing settings, is a 503 for the user, and only the reason is logged.
- **The engine file:** publishing damaged the package's `.wasm`
  ([lambda-pdf#15](https://github.com/luisfelipeluis49/lambda-pdf/issues/15)), so `scripts/engine.mjs` takes the intact
  copy embedded in its JavaScript and checks its SHA-256. `package-lock.json` pins the JavaScript around it. An upgrade
  is a reviewed change that repeats the PDF/A validation below.

### 3. Privacy

The text of invoices and drafts, drafts of sealed cases included, now passes through Cloudflare's servers. It did not
before.

- The Worker keeps nothing: no storage, no cache (`no-store`), Workers Logs off, and errors carry only a code.
- The engine cannot open an address: network and file access are off, and pages carry no images or links.
- The file names ActaZ as its creator and no person.
- Unlike the AI provider (ADR 0049), the Worker does not learn from or keep content; it is hosting, like the app's own
  server. That is why sealed cases are not excluded.
- `TODO(legal)`: Cloudflare acts as an operator under the LGPD and may process the request outside Brazil. The firms'
  contract and the privacy notice have to say so before real client data is used (#81).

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

### 6. Markup to avoid with engine 0.8.7 (replaced by section 9)

Reported to the engine with a cause and a suggested fix; the module's documentation lists them for whoever writes a page.

| Limit | Issue | What we do |
|---|---|---|
| `<thead>`, `position: fixed`, and footers without page numbers are drawn upside down | [#16](https://github.com/luisfelipeluis49/lambda-pdf/issues/16) | A first row of `<th>` cells |
| `text-indent` is ignored | [#17](https://github.com/luisfelipeluis49/lambda-pdf/issues/17) | No first-line indent |
| A paragraph with only `&nbsp;` has no height | [#18](https://github.com/luisfelipeluis49/lambda-pdf/issues/18) | `<p><br></p>` |
| `nowrap` cells overflow and are cut at the page edge | [#19](https://github.com/luisfelipeluis49/lambda-pdf/issues/19) | Fixed table layout with column widths |
| A character without a glyph breaks PDF/A | [#20](https://github.com/luisfelipeluis49/lambda-pdf/issues/20) | `Html::text` replaces it |
| Memory per character | [#22](https://github.com/luisfelipeluis49/lambda-pdf/issues/22) | The 512 KiB limit |

### 7. What it costs, and the way back

Measured on 2026-12-22 against the deployed Worker on the Free plan, from Brazil, network included:

| Document | Result |
|---|---|
| First request after a deploy | 518 ms |
| 40 paragraphs, 40 requests in a row | all answered, median 46 ms |
| 100 paragraphs, 12 requests at a time | 48 of 48 answered, median 214 ms |
| 520 KiB of source, 6 requests in a row | all answered, median 1.0 s |
| 530 to 630 Ki characters, two series at once | 2 of 6 answered; the others "exceeded resource limits" |

The Cloudflare Free plan allows 10 ms of CPU per request and tolerates more only now and then, so it is for trials and
the demo. On 2026-12-22 the owner decided against the Cloudflare Paid plan. A version for AWS Lambda (#452) was built,
never deployed, and removed on 2026-12-23 (section 8).

If the renderer is down, invoices still have their print view and drafts can be generated later. To switch between
hosts, change only `PDF_SERVICE_URL` and `PDF_SERVICE_TOKEN` on the web server: the handler uses standard `Request` and
`Response`.

### 8. 2026-12-23: blood-pdf replaces lambda-pdf, and no AWS

The owner decided to use neither lambda-pdf nor AWS any more. The next engine is
[blood-pdf](https://github.com/luisfelipeluis49/blood-pdf), which is in development. It has the same API, and its README
reports about 1 ms of CPU for an invoice and 3 ms for a 12-page report, measured on a laptop. That would fit the 10 ms of
the Cloudflare Free plan, so one Worker is enough. Nothing of this has been checked with ActaZ's documents yet.

- **The change waited for a published release.** It was made with 0.2.7 (section 9).
- **The seam stays:** one module, the `PdfRenderer` trait, and the Worker's `POST /render`. The app does not change.
- **To check before the switch** ([#467](https://github.com/luisfelipeluis49/actaz/issues/467)): a font for the Worker, since the engine brings none and PDF/A needs an
  embedded one; PDF/A-2b with veraPDF; page numbers in the footer; long tables; reading the new files back for search;
  and the markup limits of section 6.

### 9. 2026-12-24: the Worker draws with blood-pdf

`@pdfs/blood-pdf` 0.2.7 and `@pdfs/blood-pdf-fonts` 0.1.0, exact versions from npm. The contract with the app
(`POST /render`, token, limits, error codes) is unchanged. The engine's `.wasm` works as published, so the extraction and
build scripts are gone, and so is the JSR registry.

- **Files:** PDF/A-2b and tagged for screen readers (headings, paragraphs, table header and data cells; page footers and
  repeated headers are artifacts). Nothing is loaded: the Worker passes no `assets`. No `onWarning`, because warnings
  quote the document.
- **Font:** Liberation Serif, regular and bold, as before, now from the fonts package (OFL 1.1, a copy of the licence is
  beside the Worker). All three generic families are this serif: a page or footer that named another one would fall back
  to a standard PDF font, which PDF/A does not allow and which stops the render.
- **Characters:** `Html::text` keeps Latin-1 and what both faces have above it (a test compares the list with the font
  files). Vietnamese letters are new. Rare Latin letters and most combining accents are gone: an accented letter is shown
  without its accent, anything else as `?`. A character without a glyph no longer breaks PDF/A (the engine draws `?`),
  but a dingbat (`✓`, `★`, `☐`) stops the render, so the filter still matters.
- **Size:** the Worker uploads 0.31 MB gzipped. Files of everyday documents are about a third of their old size.

**Markup** (the limits of section 6 are gone or changed):

| Before | Now |
|---|---|
| No `<thead>` | The invoice lines have one, and it repeats on every page |
| Fixed table layout against overflow | Kept, with `box-sizing:border-box` on cells (below) |
| `<p><br></p>` as a blank line | Kept |
| `text-indent` ignored | Not used |
| Characters without a glyph | `Html::text`, as above |
| Memory per character | Not a problem at the 512 KiB limit, which stays to bound CPU time and memory |

New notes on markup, also in `src/services/pdf/mod.rs`:

- The engine lays out as a browser does, so `body` needs `margin:0`.
- **Bug:** in a fixed table, cell padding is added on top of percentage column widths, so the table runs past the page's
  text column (6 mm on the invoice lines). A browser keeps the two-column case at 100%. The shared style sets
  `box-sizing:border-box` on cells. Smallest case (`b` ends 4 pt past the page):
  `<style>@page{size:200pt 200pt;margin:0}body{margin:0;font:10pt serif}table{width:100%;table-layout:fixed;border-spacing:0}td{padding:0 4pt 0 0}.n{text-align:right;padding:0}</style><table><tr><td style="width:34%">a</td><td class="n" style="width:66%">b</td></tr></table>`
- **Bug:** a table with `border-collapse:collapse` can leave the border of a row behind at the foot of a page, though the
  row moved to the next one (also with `tr{break-inside:avoid}`). The shared style separates borders; the note totals, which
  collapse them, are kept whole. Smallest case, rendered with `preferCSSPageSize`:
  `<style>@page{size:200px 200px;margin:0}body{margin:0;font:20px/30px serif}p{margin:0}table{border-collapse:collapse}td{border-bottom:1px solid;padding:0}</style><p>x1<br>x2<br>x3<br>x4<br>x5</p><table><tr><td>r1</td></tr><tr><td>r2</td></tr></table>`
- **Bug:** `widows` is not kept in a paragraph of three lines: it is split 2 + 1 and should move whole. Drafts keep every
  paragraph of up to 270 characters whole. Smallest case:
  `<style>@page{size:200px 200px;margin:0}body{margin:0;font:20px/30px serif}p{margin:0}</style><p>x1<br>x2<br>x3<br>x4</p><p>a1<br>a2<br>a3</p>`
- The text column ends about 0.5 mm further right than the margin says, with or without tables (rounding in the engine).
  Left as it is.

**Checked** before the switch, on a laptop with invented data: old and new pages of drafts, a petition, invoices, both
notes and a long table side by side; veraPDF 1.30.4, flavour 2b, on all of them, also after signing with an incremental
update (the signatures verify); `rag::pdf_text` returns every character of the new files (a page's footer comes before its body, the
order the engine draws them in).

**CPU time** in local `workerd`, median of 5 fresh processes, on a laptop that was doing other work:

| Document | Pages | First request | Tenth request |
|---|---:|---:|---:|
| Invoice, 6 lines | 1 | 7.4 ms | 4.3 ms |
| São Paulo note | 1 | 6.4 ms | 2.1 ms |
| National note | 2 | 7.2 ms | 4.8 ms |
| Petition | 4 | 7.4 ms | 4.3 ms |
| Contract | 6 | 8.8 ms | 5.4 ms |
| Invoice, 90 lines | 8 | 14 ms | 10 ms |
| Table, 300 rows | 21 | 20 ms | 11 ms |
| 505 KiB of paragraphs | 159 | 33 ms | 20 ms |
| Invoice, 1,900 lines | 79 | 93 ms | 64 ms |

This is more than blood-pdf's README reports (about 1 ms an invoice), which was measured without tags, PDF/A or embedded
fonts.

**On Cloudflare**, Free plan, 2026-12-25, from Brazil, invented text. The CPU time comes from `wrangler tail`, which drops
part of the events under load. The answer time includes the network.

| Document | Pages | CPU, median | CPU, highest | Answer, median |
|---|---:|---:|---:|---:|
| Invoice, 6 lines | 1 | 3 ms | 8 ms | 44 ms |
| Contract | 3 | 4 ms | 5 ms | 37 ms |
| Contract | 10 | 6 ms | 8 ms | 66 ms |
| Contract | 29 | 12 ms | 17 ms | 129 ms |
| Contract | 95 | 37 ms | 47 ms | 464 ms |
| Contract, 474 KiB of source | 132 | 50 ms | 54 ms | 717 ms |
| Invoice, 12 at once | 1 | 5 ms | 24 ms | 134 ms |
| Contract, 12 at once | 3 | 5 ms | 19 ms | 154 ms |
| Contract, 8 at once | 29 | 15 ms | 41 ms | 751 ms |
| Contract, 5 at once | 95 | 37 ms | 66 ms | 2.2 s |

All 232 requests were answered. Documents of up to about ten pages stay under the Free plan's 10 ms. Longer ones, and
some requests in a burst, go over it and rely on the slack Cloudflare allows; none was refused here, but nothing
guarantees that for steady traffic. A refused request answers 503 and can be repeated.

## Consequences

- **ADR 0066 changes:** drafts are deterministic in content but not byte for byte, because the file carries the time it
  was made. Nothing compares bytes: a repeated request returns the stored document by `request_id`.
- PDF generation now depends on the network and on a second deployment with its own token.
- Older drafts keep their files. Their accents, which the old extractor broke, are read correctly when the document is
  indexed again.
- Real output (drafts and invoices, with unsupported characters) was validated as PDF/A-2b with veraPDF. This is a manual
  step, to repeat on every engine upgrade; CI runs the real engine and checks the PDF/A and structure marks, the embedded
  fonts, the page count, that every kept character has a glyph, and that no address is opened.
