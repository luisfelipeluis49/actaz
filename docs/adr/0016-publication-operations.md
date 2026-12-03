# ADR 0016: Publication operations (cancelled publications, tribunal freshness, caderno reconciliation)

- **Status:** Accepted
- **Date:** 2026-12-03
- **Issues:** #91, #90, #89 (spike 0007 drafts 6, 4 and 3)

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
  and dates only.
- `deadlines` gains nullable `cancelled_at`, `cancelled_by_id`, `cancellation_reason`. A deadline is open when
  `completed_at IS NULL AND cancelled_at IS NULL`. Cancellation is not completion: the two are kept apart so the
  filing workflow (#29) and cancellation never overwrite each other.
- A recalculation or cancellation supersedes any pending #25 calendar review of the deadline.
- No notification channel exists yet: the Prazos page and a dashboard widget show the reviews (`TODO(notifications)`).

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
  (Res. CNJ 65/2008 numbering, checked against live DJEN data because the CNJ site refused the request).
- A tribunal is flagged when the business days strictly between `last_sent_on` and today reach
  `DJEN_FRESHNESS_BUSINESS_DAYS` (default 2). Days are counted with the #25 court calendar for that tribunal
  (`court_calendar` + `is_excluded`): weekends, national holidays and the tribunal's own entries. Only TJSP, TRT2 and
  TRF3 have `courts` rows, so other tribunals are counted with national and segment days only. Today is not counted,
  because its batch may still arrive. A tribunal of an active case that is missing from DJEN's list is flagged as
  "not in the list".
- The warning shows in the publications inbox and in the dashboard widget (needs `law.publications.view`).

## Consequences

- Recalculation never needs new engine code: it rebuilds the request with `request_for` and changes only the
  trigger date, so the same tests and rule versions apply.
- Deadlines created before the engine (#24) can only be kept or cancelled.
- The freshness warning is a heuristic: a small tribunal can legitimately send nothing for two business days. N is
  configurable for that reason.
