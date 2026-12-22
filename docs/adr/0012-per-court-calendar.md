# ADR 0012: Per-court holiday and suspension calendar

- **Status:** Accepted
- **Date:** 2026-12-03
- **Issue:** #25 (builds on ADR 0011 and spike 0008)

## Context

The deadline engine (ADR 0011) knows only national statutory holidays and the Justiça Federal Art. 62 days. Every
court also has its own holidays, closures (Art. 216 CPC), suspensions, reduced hours and system outages (Art. 224 §1º
CPC). They come from court acts and change during the year, sometimes retroactively. Missing data makes a computed date
earlier than the real one, which is safe. Revoked or moved entries make it later, which is unsafe (spike 0008 §6).

## Decision

1. **Pure engine, database-backed snapshot.** `models::calendar_entry::court_calendar` loads the entries that apply to
   one firm and court into an in-memory `CourtCalendar`, which implements `NonWorkingDays` and delegates national days
   to `NationalCalendar`. The engine does no I/O. The trait gains one defaulted method, `entry_refs`, and
   `Calculation` gains `calendar_entries`, so each stored calculation names the entry revisions it ran with. Rule
   version: `2026-12-03.2`.
2. **Entry types encode the legal effect.** Holiday, no court business and court recess exclude the day. A deadline
   suspension stops counting. Partial hours and outages only move a start or end day. The Art. 220 CPC window is never
   stored as an entry.
3. **Append-only revisions.** An entry is identified by `entry_key` and versioned by `revision`. A revision or
   revocation inserts a new row; only the previous row's `is_current` flag changes.
4. **Never change a fatal date silently.** A change to an active entry recomputes the affected open deadlines and
   stores a `deadline_reviews` proposal when the fatal date would change. A user with `law.cases.manage` accepts or
   dismisses it; both are logged.
5. **Completeness is explicit.** `court_calendar_years` marks a court year as complete. Only then does the "calendar
   not configured" warning disappear. Having some entries is not enough (e.g. TRT2's partial data).
6. **Unknown records medium is conservative.** Entries limited to electronic or physical records are reported, not
   applied, until cases record their medium.
7. **TJSP import as suggestions.** A daily job (off by default, `TJSP_CALENDAR_IMPORT_ENABLED`) stores TJSP feed rows
   as global suggestions. Nothing imported is applied until a firm approves it.

8. **A skipped city calendar is said, never guessed (#430).** A calculation for a court with unit calendars, made
   without a unit, carries the `court_unit_not_chosen` warning, and one made with a unit that has no applied entry of
   its own in some year of the calculation carries `court_unit_without_calendar`, naming those years. A unit is filled
   in only from an exact, unique match of a publication's órgão to a unit name, shown to the lawyer and changeable;
   the case number's origin code is not mapped to units, because no official table is in the repository. Choosing a
   unit moves a fatal date later, so a wrong automatic choice would be a missed deadline.

## Tenancy: documented exception to AGENTS.md rule 1

AGENTS.md rule 1 requires `firm_id NOT NULL` on every tenant-owned table. These rows are **not tenant-owned**:

- `courts`, `court_units` and `court_calendar_years`: public reference data, no firm or client information;
- `calendar_entries` with `firm_id IS NULL`: global entries (seeded, imported or statute-based).

They hold only public court acts. The exception is enforced and tested:

- **Reading:** every firm can read global rows; queries always add `firm_id IS NULL OR firm_id = <current firm>`.
- **Writing:** firms can never modify global rows. `CalendarEntryPolicy::update` returns false for them, so the UI
  answers 403 (their existence is public, so no 404 is needed). Test: `global_entries_are_read_only_for_firms`.
- **Firm rows:** `calendar_entries` with a `firm_id`, and every `deadline_reviews` row, are tenant-owned. They are
  applied, listed and editable only for that firm; other firms get 404. Tests: `firm_entries_are_isolated_across_tenants`
  and the 404 cases in the review tests.
- **Audit:** global rows are audited by their own revision rows (they have no firm for `activity_log`); firm actions
  are logged in `activity_log`.

## Design choices the owner can revisit

- **Approval is per firm.** Approving an imported or seeded suggestion creates an active entry **owned by that firm**;
  the global suggestion stays as it is for every other firm. Seeded data is global. Promoting a firm's entry to global
  reference data needs a platform role that does not exist yet.
- **No second-person verification** (owner decision): an entry takes effect when saved, and every change is logged.
- **Permissions:** `law.calendar.view` (Administrator and both lawyer profiles) and `law.calendar.manage`
  (Administrator; admins may grant it to other profiles).
- **Recalculation runs inline** in the request that changes the entry. If firms accumulate many open deadlines it can
  move to a queued job without changing the rules.

## Consequences

- TJSP deadlines for 2026 and 2027 use the Provimento CSM dates and no longer carry the "calendar not configured"
  warning. TRT2 and TRF3 deadlines keep it until their years are marked complete.
- Calculations in progress elsewhere that create deadlines for `8.26` after seeding (e.g. other modules' tests) now
  skip TJSP days.
- `models::deadline::court_calendar` is now `async` and takes the firm, court and start date; `calculate_or_invalid` is
  `async` and takes the firm. `create_deadline_for_case` keeps its signature.
