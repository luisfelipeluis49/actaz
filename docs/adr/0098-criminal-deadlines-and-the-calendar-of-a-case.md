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
warning goes with the date and into the stored trail (`kind_against_area`). A case without an area gets the warning too, with
a civil count, except in a labour court, which has no criminal cases. ActaZ has no area for the ECA, whose procedures also run
in calendar days (Lei 8.069/1990 art. 152 §2º). So a civil count gets the same warning, with its own text, when the organ or the
court of the case or of the act names "infância". Nothing is counted in another way there until the legal question is answered.
A deadline that is counted again (a changed publication or calendar, a portal date, a correction) gets its warning again.

Deadlines stored before are not changed. "Prazos" lists the open civil counts of criminal cases, without a criminal date: the
same act may have another length there, as an appeal, with 15 business days in the CPC and 5 days in the CPP (art. 593). Each
one opens the correction form (ADR 0097) with the criminal count chosen and the length empty, and a person fills it in and saves. The civil counts of cases without
an area have a list of their own, which leads to the case: nobody knows whether they are wrong. The assistant marks a
deadline by the same rule as the list (`services::criminal_recount`).

When the kind changes in a form, a date never moves to another trigger by itself, because the gazette adds a day to it. The day
of a confirmed electronic citation, which criminal procedure does not have, becomes the day of the notice (`manual`), also as the
second date next to the gazette, and also when the Domicílio brings it. Of the two dates the earlier one is adopted, as always.

The deadlines that ActaZ derives from a hearing or an expert examination are rules of the CPC. In a criminal case they are
refused, and the page leads to "Novo prazo", where the person chooses the kind.

### 4. A case has one calendar

`models::case_court` decides the court of a case, for every form and job:

1. the court chosen for this deadline;
2. the answer kept on the case (`legal_cases.calendar_ref`), while it is about the same tribunal;
3. the tribunal, with the comarca written on the case when it is exactly one known place of that tribunal.

The tribunal is a superior court when the case or the act names one, else the one of the CNJ number, else the one of the text.
The superior court wins because a case keeps its number there (Res. CNJ 65/2008), and a state holiday does not count in
Brasília. A case in the superior instance whose court nobody named has no known tribunal: only the national rules count.

For a case that is not in its comarca, steps 2 and 3 give no place: nobody is asked, an older answer does not count, and the
case page refuses a new one. A court chosen for one deadline still counts.

A city holiday makes a fatal date later. So a name counts only when it is the same name, apart from accents, case,
"Comarca de" and the state. The comarca is used only while the case is in it. It is not when the instance is another one, the
phase is an appeal, or the organ is a câmara, a turma or a turma recursal: these sit at the seat of the tribunal. The same
holds for one act: a publication or a communication of an organ that is not known to be of the first instance gets no city
holidays, and neither does one whose organ names another known place of the tribunal, as in a carta precatória
(`CourtDirectory::place_of_act`).

When no place is known and the tribunal has some, "Novo prazo" and the correction ask once. "Outro lugar, fora desta lista"
is also an answer. The answer is forgotten when the number, the court, the comarca, the state or the instance of the case
changes, or when the phase or the organ takes the case out of its comarca. An answer is written with the case locked
and read again (firm, then case, ADR 0019), so one that is given while an appeal is saved does not survive it. Without an answer the warning of #430 stays.

The case page shows the place that counts and who said it. People who may edit the case change it there or take it away. Under
it are the open deadlines whose date is another one with the calendar of their act (`services::place_recount`). None of them
changes alone, and what the page offers depends on the organ of the publication or the communication:

| The act | What the page shows | The correction opens with |
|---|---|---|
| Of an organ of the comarca of the case | both dates | the calendar of the case |
| Of a câmara, or of another comarca | nothing when it was counted without a comarca; else the earlier date | the tribunal, without a comarca |
| Of its own comarca, with that one chosen | nothing | |
| Of an unknown organ, or typed by hand, counted without a comarca | "confira o órgão", and no later date | what is stored |
| Typed by hand, with a comarca chosen for it | both dates | the calendar of the case |

This replaces "a unit is never added by the server on its own" (#430) for the calendar of a case. On a publication the rule
stays: the form shows the place already chosen, only for an organ of the first instance, and an empty field means none. A place
chosen on a publication becomes the answer of the case only when the person ticks the box for it.

## Consequences

- New columns: `deadlines.recess_rule`, `legal_cases.calendar_ref`. Neither holds personal data.
- Rule version `2026-12-25.3`. Civil and substantive dates do not change with it.
- A case with a known comarca now gets that calendar in new deadlines. Stored deadlines keep the court they were counted with.
- A communication of the Domicílio without a term in days gets 2 days in a criminal case, the shortest term of the CPP (arts.
  382 and 619), and its title says that it is provisional.
- Substantive criminal deadlines (CP art. 10, start day included) are not counted by ActaZ. The warning says so.
- The legal questions still open are listed in deadlines.md §2d.
