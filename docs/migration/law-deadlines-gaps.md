# LAW-DEADLINES (#282): ported so far, and what is still open

Rule version of the engine is unchanged: `2026-12-04.7`.

## Ported

| Slice | Where |
| --- | --- |
| Deterministic engine, national and court calendars, warnings | `support/deadlines` (PR #294) |
| Court, unit and year models, time zone for a court | `models/court.go` |
| Calendar entry revisions (append-only), loader for the engine | `models/calendar_entry.go`, `models/court_calendar.go`, `support/courtcalendar` |
| Deadline model, reviews, recalculation proposals | `models/deadline.go`, `support/deadlinecalc` |
| Calendar pages, suggestions inbox, review accept/dismiss | `handlers/calendar`, `handlers/deadlinereviews`, `policies/calendar.go` |
| Deadline list, create form, store, live preview, workflow state machine | `handlers/deadlines`, `policies/deadline.go`, `models/deadline.go` |

## Behaviour notes

- A calendar write and the reviews it proposes run in one transaction, so a failed recalculation never leaves a
  revision behind without its reviews (the Rust code wrote them one after the other).
- A write on an entry that stopped being current (two members saving at once) returns `courtcalendar.ErrStale`
  instead of overwriting; the Rust code answered 409 in the same case.
- Activity metadata is built from maps, so keys are sorted like the Rust `serde_json` output.
- The court calendar seeder is part of the test baseline (`tests/tests.go`), like the Rust tests that seeded it.

## Not yet ported (next slices of #282)

- Deadline details page and the work workflow (assign, start, file with proof, double-check, return, `/conclusao`):
  filing proofs are stored in the Vault, so they follow DOCS (#287). The state machine itself is ported and tested.
  Note: the workflow/detail assertions at the end of `cancelling_requires_a_reason_and_closes_the_deadline` in `tests/publication_reviews.rs` will be completed once `/erp/juridico/prazos/{id}` and `/inicio` land.
- The TJSP calendar importer and its job, and the 2027 seed tests (the Go seeder never revises a row, so the
  "reseeding turns suggestions into revisions" tests of Rust have no Go counterpart until the importer lands).

## Hearings and expert examinations (ported)

- `Erp/Law/Hearings/Index`, the dialogs, the derived deadlines and the dossier's `court_events` section are in
  `handlers/courtevents`. A hearing or examination of a case the member may not see answers 404 (sealed cases, #28).
- The hearing and expert-examination rules (`models.HearingRules`, `models.ExaminationRules`) are static tables; the
  engine counts every date (AGENTS.md rule 5).
- Not yet covered: the time-zone tests (`time_zones_come_from_the_unit_then_the_court_then_sao_paulo`,
  `a_filing_in_campo_grande_is_read_in_campo_grande_time`) and `a_new_closure_before_a_hearing_proposes_an_earlier_backward_date`
  need the court-unit seeder and the TJSP importer.
