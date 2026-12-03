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

## Consequences

- Recalculation never needs new engine code: it rebuilds the request with `request_for` and changes only the
  trigger date, so the same tests and rule versions apply.
- Deadlines created before the engine (#24) can only be kept or cancelled.
