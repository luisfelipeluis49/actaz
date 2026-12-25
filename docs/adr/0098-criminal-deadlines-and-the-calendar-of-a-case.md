# ADR 0098: Criminal Deadlines, and the Court Calendar a Case Uses

- **Status:** Accepted
- **Date:** 2026-12-25
- **Issue:** [#519](https://github.com/luisfelipeluis49/actaz/issues/519)
- **Related:** [ADR 0011](0011-deterministic-deadline-engine.md) (engine), [ADR 0012](0012-per-court-calendar.md) (calendar), [ADR 0097](0097-changing-a-deadline.md) (corrections)

## Context

Every procedural deadline was counted in business days (CPC art. 219). Criminal deadlines run in calendar days (CPP art.
798), so ActaZ gave dates that were too late. And the comarca written on a case was ignored: its city holidays only
counted when someone picked the court by hand.

## Decision

### 1. Criminal procedure is a kind of its own

`DeadlineKind::Criminal`, with its own walk (`src/support/deadlines/criminal*.rs`) and its own citations. It shares no
step with the civil count, so a change in one never moves the other. The rules, with their articles, are in
[deadlines.md §2d](../domain/deadlines.md).

Where the law is not clear, the earlier date is adopted, a warning says so, and the code has `TODO(legal)`.

### 2. The suspension of art. 798-A is a question, never an assumption

`recess_rule` keeps the answer: no exception, accused in custody, Lei Maria da Penha, or urgent measure. Without an answer
the time is not suspended, which gives the earlier date, and a warning shows the other one. The forms refuse to save while
the answer would change the date. A deadline made by the system (Domicílio) keeps the earlier date and the warning.

### 3. The area of the case suggests the kind; it never changes a deadline

A case of the area `direito-penal` starts the forms with the criminal count. The person may choose another kind, and then a
warning goes with the date and into the stored trail (`kind_against_area`).

Deadlines stored before are not changed. "Prazos" lists the open civil counts of criminal cases with both dates. Each one
opens the correction form (ADR 0097) with the criminal count chosen, and a person saves it.

### 4. A case has one calendar

`models::case_court` decides the court of a case, for every form and job:

1. the court chosen for this deadline;
2. the answer kept on the case (`legal_cases.calendar_ref`), while it is about the same tribunal;
3. the tribunal of the CNJ number, or of the text of the court when there is no number, with the comarca written on the
   case when it is exactly one known place of that tribunal.

A city holiday makes a fatal date later. So a name counts only when it is the same name, apart from accents, case,
"Comarca de" and the state. On appeal the comarca is not used: the deadline runs at the seat of the tribunal.

When no place is known and the tribunal has some, "Novo prazo" and the correction ask once. "Outro lugar, fora desta lista"
is also an answer. The answer is forgotten when the number, the court, the comarca, the state or the instance of the case
changes. Without an answer the warning of #430 stays.

This replaces "a unit is never added by the server on its own" (#430) for the calendar of a case. On a publication the rule
stays: the form shows the place already chosen, only for an organ of the first instance, and an empty field means none.

## Consequences

- New columns: `deadlines.recess_rule`, `legal_cases.calendar_ref`. Neither holds personal data.
- Rule version `2026-12-25.3`. Civil and substantive dates do not change with it.
- A case with a known comarca now gets that calendar in new deadlines. Stored deadlines keep the court they were counted with.
- Substantive criminal deadlines (CP art. 10, start day included) are not counted by ActaZ. The warning says so.
- The legal questions still open are listed in deadlines.md §2d.
