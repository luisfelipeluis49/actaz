# ADR 0088: One PDF Module, Drawn by a lambda-pdf Worker, and Font-Aware PDF Text

- **Status:** Accepted; engine and hosting replaced by the decision of 2026-12-23 (section 8)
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

### 6. Markup to avoid with engine 0.8.7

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

- **The change waits for a published release.** Until then the Worker runs the pinned lambda-pdf, for trials and the demo.
- **The seam stays:** one module, the `PdfRenderer` trait, and the Worker's `POST /render`. The app does not change.
- **To check before the switch** ([#467](https://github.com/luisfelipeluis49/actaz/issues/467)): a font for the Worker, since the engine brings none and PDF/A needs an
  embedded one; PDF/A-2b with veraPDF; page numbers in the footer; long tables; reading the new files back for search;
  and the markup limits of section 6.

## Consequences

- **ADR 0066 changes:** drafts are deterministic in content but not byte for byte, because the engine writes a new file
  `/ID` each time. Nothing compares bytes: a repeated request returns the stored document by `request_id`.
- PDF generation now depends on the network and on a second deployment with its own token.
- Older drafts keep their files. Their accents, which the old extractor broke, are read correctly when the document is
  indexed again.
- Real output (drafts and invoices, with unsupported characters) was validated as PDF/A-2b with veraPDF. This is a manual
  step, to repeat on every engine upgrade; CI runs the real engine and checks the PDF/A marks, the page count, that every
  kept character has a glyph, and that no address is opened.
