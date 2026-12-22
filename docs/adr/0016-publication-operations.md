# ADR 0016: Publication operations (cancelled publications, tribunal freshness, caderno reconciliation)

- **Status:** Accepted
- **Date:** 2026-12-03
- **Issues:** #91, #90, #89 (spike 0007 drafts 6, 4 and 3); decision 4 and the amendments marked #107

## Context

ADR 0013 captures DJEN publications with targeted queries. Three operational gaps remain: a publication can be
cancelled or corrected after a deadline was created from it (#91); a tribunal can stop sending batches without
anyone noticing (#90); and targeted queries can miss items (#89).

## Decision

### 1. Publication reviews (#91)

- The import only **flags**. When `refresh()` sees a new content hash, every open deadline linked through
  `publication_deadlines` gets a `publication_reviews` row (`kind` cancelled or changed, `status` pending, hashes
  before and after). A partial unique index keeps one pending review per deadline; later changes update it.
- A lawyer with `law.cases.manage` decides: keep, recalculate (the #24 engine with the stored rule and a trigger date
  the lawyer confirms, previewed before saving and re-checked on save), or cancel. Every decision is logged with ids
  and dates only. Since #430 a recalculation may also set or remove the comarca or unit of the deadline's court
  (ADR 0012, decision 8); it starts on the saved one and is never filled in from the publication.
- `deadlines` gains nullable `cancelled_at`, `cancelled_by_id`, `cancellation_reason`. A deadline is open when
  `completed_at IS NULL AND cancelled_at IS NULL`. Cancellation is not completion: the two are kept apart so the
  filing workflow (#29) and cancellation never overwrite each other.
- A recalculation or cancellation supersedes any pending #25 calendar review of the deadline.
- Opening or updating a review notifies the deadline assignee (or case lead / firm admin fallback) through the
  in-app and e-mail notification service (#101), with sealed-case redaction; the Prazos page and dashboard widget
  also list pending reviews.

See `docs/domain/publication-reviews.md`.

### 2. Tribunal freshness (#90)

- A daily job (`CheckTribunalFreshness`, 10:30 UTC = 07:30 in São Paulo) sends one request to
  `GET /api/v1/comunicacao/tribunal` through the process-wide DJEN limiter and upserts `djen_tribunals`
  (acronym, name, state, `last_sent_on` = `dataUltimoEnvio`, `checked_at`). It runs only when both
  `DJEN_IMPORT_ENABLED` and `DJEN_FRESHNESS_ENABLED` (default false) are true. A failed check keeps the previous
  rows; client errors are mapped to `SourceError` (no URL, no body), as in ADR 0013.
- **`djen_tribunals` is global reference data**, like #25's `courts`: it has no `firm_id`, holds only public facts
  about tribunals (DJEN's own list), and firms only read it. This is a documented exception to AGENTS.md rule 1.
- Response shape (one live request, 2026-12-03): an array of `{ uf, nomeEstado, instituicoes: [{ sigla, nome,
  dataUltimoEnvio: "dd/MM/yyyy", active? }] }`. `uf` is empty for national bodies; a tribunal can be listed under
  several states (TRF1 appears in each state of its region), so entries are merged by acronym, keeping the latest
  date. `active` appears only on CJF and is ignored. 93 institutions were listed; STF is absent.
- The firm's tribunals come from the CNJ number (`J.TR`) of its **active** cases, read through `LegalCase::text()`
  and only for cases the user may see (#28). `support::tribunals::djen_acronym` maps `J.TR` to DJEN's acronym
  (Res. CNJ 65/2008 Art. 1º §5º and its annexes, compiled text checked on 2026-12-03, and live DJEN data).
- A tribunal is flagged when the business days strictly between `last_sent_on` and today reach
  `DJEN_FRESHNESS_BUSINESS_DAYS` (default 2). Days are counted with the #25 court calendar for that tribunal
  (`court_calendar` + `is_excluded`): weekends, national holidays and the tribunal's own entries. Only TJSP, TRT2 and
  TRF3 have `courts` rows, so other tribunals are counted with national and segment days only. Today is not counted,
  because its batch may still arrive. A tribunal of an active case that is missing from DJEN's list is flagged as
  "not in the list".
- The warning shows in the publications inbox and in the dashboard widget (needs `law.publications.view`).

### 3. Caderno reconciliation (#89)

**Caderno format** (investigated 2026-12-03 with a handful of requests: the metadata of a few tribunals and one small
tribunal's file, streamed in memory and discarded; nothing was written to disk or committed):

- `GET /api/v1/caderno/{sigla}/{yyyy-mm-dd}/D` answers JSON metadata: `tribunal`, `sigla_tribunal`, `meio` (`D`),
  `status` (`Processado` or `Sem comunicações`), `versao`, `data`, `total_comunicacoes`, `numero_paginas`,
  `tamanho_bytes` (a number, or `""` when there is no file), `hash` (SHA-256 hex, or `""`) and `url`.
- `url` is a presigned object-storage link valid for about 5 minutes. It is fetched right before the download and
  is never logged or stored.
- The file is a ZIP (`application/x-zip`) with one JSON entry per page (`{SIGLA}-D-{date}_{n}.json`, about 1,000
  communications and 5 MB uncompressed each), each `{ "count": n, "items": [...] }`. Items have the search API's
  shape (`link` was `null`), so the #27 parser reads them unchanged.
- Entries are deflated with sizes in the local headers (general-purpose bit 3 unset; flag `0x0002` is only the
  deflate option). No ZIP64 was seen. The SHA-256 in the metadata matched the ZIP bytes, and the item count matched
  `total_comunicacoes`.
- Sizes vary a lot: one small tribunal had 3,041 items in 2.7 MB; TJSP had 226,949 items, 227 pages and 124 MB for
  the same day.

**Decision:**

- A daily job (`ReconcileCadernos`, 11:30 UTC = 08:30 in São Paulo, after the 03:15 targeted import) runs only when
  `DJEN_IMPORT_ENABLED` and `DJEN_CADERNO_ENABLED` (default false) are true. It reconciles the **previous business
  day** (the targeted import has re-checked it by then).
- Tribunals come from the CNJ numbers of each firm's **active** cases (same `J.TR` mapping as decision 2). Each
  tribunal's caderno is downloaded **once** and matched against every firm that has cases there.
- The body is streamed (`client::get(url).stream()`) into a bounded channel and read on a blocking thread by a
  sequential ZIP reader (`services::publications::caderno::scan`): local headers only, every byte hashed, one entry
  inflated at a time (`flate2`) with a 64 MiB cap per entry and 1 GiB per file. Data descriptors (bit 3), ZIP64
  and methods other than stored/deflate are refused rather than guessed. Memory is one page, not the day.
- Each item is checked in memory against the firm's 20-digit CNJ numbers (all its cases, sealed ones read through
  `LegalCase::text()`) and its active members' (OAB number, state) pairs. Non-matching items are dropped as they
  are read (LGPD Art. 6º III); matches are kept in memory until the end.
- Only after the file's SHA-256 equals the metadata's are matches used. A mismatch drops them all.
- Matches the firm already stored (same `source = djen` and `source_id`) count as "already imported" and are **not**
  re-stored, so a caderno copy can never create a spurious revision or a #91 review. The others go through the
  normal pipeline (`import::import_items`: matching, sealing, minimisation) and count as **missed by the targeted
  queries**.
- Each run writes one `caderno_runs` row per firm (tribunal, date, version, status, items scanned, matched by CNJ
  and by OAB, already imported, missed, bytes, duration, hash ok, a fixed error reason). Counts only: no content,
  no URL. Administrators see them at `/erp/juridico/reconciliacao-cadernos` (new permission
  `law.publications.audit`, seeded for the Administrator profile).
- The download sits behind a `CadernoSource` trait; tests use `FakeCadernoSource` with ZIPs built in memory from
  synthetic items.

### 4. The import on by default, under the round-2 limits (#107; #81 round 2, F1, G4, G5, B11)

Gemini's round-2 answers are the decisions (#81). F1 allows the DJEN import for a commercial SaaS under limits, so:

- **`DJEN_IMPORT_ENABLED` defaults to true** (`src/config/services.rs`, `.env.example`). It can still be set to false.
- **Targeted queries only:** `numeroOab` + `ufOab` of active members' active registrations, and `numeroProcesso` of
  registered active or suspended cases. No query by the firm's registration (owner decision B7), by tribunal, text or
  party.
- **Rate limiting:** every DJEN API call (search, tribunal list, caderno metadata) goes through the one process-wide
  limiter, now a token bucket (20 requests, one token every 3 s) with exponential backoff on consecutive 429s
  (1 → 16 minutes, reset by any other answer), on top of the 60 s pause when `x-ratelimit-remaining` hits zero.
- **Storage:** only publications linked to the firm are stored; the rest are dropped in memory. The purpose goes in
  the ROPA (#105).
- **No whole cadernos.** F1 rules out downloading entire cadernos, which is exactly what decision 3 (#89) does. The
  reconciliation therefore **stays off**: it keeps its own `DJEN_CADERNO_ENABLED` (default false), which must not be
  set while F1 stands, and turning the import on never turns it on (the job checks both flags; tested). The code is
  kept for a future decision or a CNJ agreement. The freshness check (decision 2) stays allowed: one small request a
  day, no communications.
- **G4 (cancelled communication):** the review banner says the intimation may be void until republished (CPC Art.
  280) and that the fatal date is unchanged; the decision form starts on "keep" (it used to pre-select "cancel"), so
  nothing changes without the lawyer's choice.
- **G5 (corrected communication):** the original, earlier fatal date stays active. The review page shows, side by
  side, the date counted from the correction (computed by the #24 engine with the stored rule, from the new
  availability date, or from the day ActaZ detected the new content when DJEN kept the old date), and pre-fills it
  for "Recalcular". Only deadlines counted from the availability date get it. Only the lawyer's decision changes
  the deadline.
- **B11:** checked live on 03/12/2026: a letter suffix is a distinct registration and is kept; see `docs/domain/publications.md` §3.1.

The G4/G5 banner texts are in `resources/js/components/deadlines/PublicationReviews.tsx`
(`publicationReviewStrings.cancelledBanner` / `changedBanner`).

## Consequences

- Recalculation never needs new engine code: it rebuilds the request with `request_for` and changes only the
  trigger date, so the same tests and rule versions apply.
- Deadlines created before the engine (#24) can only be kept or cancelled.
- The caderno is a coverage check, not a capture path: it only looks at tribunals where the firm has active cases,
  so an OAB-only communication from another tribunal is still left to the targeted OAB queries.
- Enabling the reconciliation downloads up to about 130 MB a day per large tribunal. It stays off by default, and
  F1 (decision 4) rules it out for now.
- The freshness warning is a heuristic: a small tribunal can legitimately send nothing for two business days. N is
  configurable for that reason.
