# ADR 0011: Deterministic Deadline Engine

- **Status:** Accepted
- **Date:** 2026-12-03
- **Issue:** #24

## Context

A missed fatal date is the costliest error a law firm can make. Brazilian deadlines depend on:

- business days (Art. 219 CPC);
- the national, court and local holidays that define those days;
- the 20/12–20/01 recess (Art. 220);
- gazette publication rules (Art. 224 CPC; Lei 11.419/2006);
- for substantive deadlines, Código Civil Art. 132.

AGENTS.md rule 5 forbids computing deadlines with an LLM. Per-court calendars (#25) are built separately from the engine.

## Decision

1. **Pure engine:** `src/support/deadlines/` holds plain Rust functions. They do no I/O, read no clock, use no floats, and bound every loop. `calculate(&DeadlineRequest, &dyn NonWorkingDays) -> Result<Calculation, DeadlineError>`.
2. **Calendar trait:** `NonWorkingDays::non_working_reason(court, date) -> Option<NonWorkingReason>` and `has_local_calendar(court)`.
   - The reason's *kind* encodes its legal effect: excluded day (Art. 216), suspension of counting, or a day that can't be a start or end day (Art. 224 §1º).
   - The Art. 220 recess lives in the engine, not in calendars, because it suspends counting but not court business.
   - `NationalCalendar` ships now. #25 adds a database-backed calendar that delegates national days to it.
3. **Calculation trail:** every result has an ordered trail (date, kind, pt-BR description, legal basis) and coded warnings. It is stored as JSON on the deadline, so the result can be audited later without recomputing.
4. **`rule_version`:** a constant stored with every calculation. Any rule change bumps it and adds tests citing the statute. Stored calculations are never rewritten silently; #25 flags affected deadlines and shows the before and after.
5. **Conservative uncertainty:** where the statute is ambiguous, the engine picks the reading that gives the **earlier** fatal date. It flags the choice with `TODO(legal)` and a user-facing warning.

## Consequences

- Rules are testable with plain `#[test]` tables, with no database (`tests/deadline_engine.rs`).
- Until #25, every computed date carries a "court calendar not configured" warning. It can be earlier than the real date, never later.
- Changing a rule is an explicit, versioned event, and stored deadlines keep the version they were computed with.
