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
- The `publication_reviews` prop of the deadline list is an empty list until LAW-PUBS (#283) lands.
- Hearings and expert examinations with their deadlines.
- The TJSP calendar importer and its job, and the 2027 seed tests (the Go seeder never revises a row, so the
  "reseeding turns suggestions into revisions" tests of Rust have no Go counterpart until the importer lands).
