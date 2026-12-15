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
| Deadline list, create form, store, live preview, workflow state machine, `FiledAfter` | `handlers/deadlines`, `policies/deadline.go`, `models/deadline.go` |
| TJSP calendar importer, queue job, `FindOrCreateComarca` | `services/tjspcalendar`, `jobs/tjsp_calendar.go`, `models/court.go`, `bootstrap/app.go` |
| 2027 calendar, time-zone, backward-hearing, and round-2 HTTP tests | `tests/feature/court_calendar_2027_test.go`, `tests/feature/deadline_round2_http_test.go`, `tests/feature/tjsp_calendar_import_test.go` |

## Behaviour notes

- A calendar write and the reviews it proposes run in one transaction, so a failed recalculation never leaves a
  revision behind without its reviews (the Rust code wrote them one after the other).
- A write on an entry that stopped being current (two members saving at once) returns `courtcalendar.ErrStale`
  instead of overwriting; the Rust code answered 409 in the same case.
- Activity metadata is built from maps, so keys are sorted like the Rust `serde_json` output.
- The court calendar seeder is part of the test baseline (`tests/tests.go`), like the Rust tests that seeded it.

## Not yet ported (next slice of #282)

- Deadline details page and the work workflow (`/erp/juridico/prazos/{id}`, assign, start, file with proof,
  double-check, return, `/conclusao`): filing proofs are stored in the Vault. The state machine and `models.FiledAfter`
  are ported and tested; the HTTP routes and `tests/deadline_workflow.rs` (13 tests),
  `tests/deadlines.rs::completing_a_deadline_needs_a_filed_proof_and_logs_it`, and
  `tests/deadline_round2_http.rs::a_filing_in_campo_grande_is_read_in_campo_grande_time` land in the next PR.
  Note: the workflow/detail assertions at the end of `cancelling_requires_a_reason_and_closes_the_deadline` in `tests/publication_reviews.rs` will also be completed once `/erp/juridico/prazos/{id}` and `/inicio` land.
- `tests/court_calendar_2027.rs::reseeding_turns_the_25_suggestions_into_revisions`: the Go seeder never revises an
  existing row (revisions are left to `support/courtcalendar`, ADR 0012), so this Rust-seeder migration test has no
  Go counterpart.

## Hearings and expert examinations (ported)

- `Erp/Law/Hearings/Index`, the dialogs, the derived deadlines and the dossier's `court_events` section are in
  `handlers/courtevents`. A hearing or examination of a case the member may not see answers 404 (sealed cases, #28).
- The hearing and expert-examination rules (`models.HearingRules`, `models.ExaminationRules`) are static tables; the
  engine counts every date (AGENTS.md rule 5).
- Time-zone resolution (`TestTimeZonesComeFromTheUnitThenTheCourtThenSaoPaulo`) and backward-hearing recalculation
  (`TestANewClosureBeforeAHearingProposesAnEarlierBackwardDate`) are ported in `tests/feature/court_calendar_2027_test.go`.
