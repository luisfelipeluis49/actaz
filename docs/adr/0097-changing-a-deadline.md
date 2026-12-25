# ADR 0097: Correcting, Re-dating and Cancelling a Deadline, and Who May Answer for One

- **Status:** Accepted
- **Date:** 2026-12-25
- **Issue:** [#519](https://github.com/luisfelipeluis49/actaz/issues/519)
- **Related:** [ADR 0011](0011-deterministic-deadline-engine.md) (engine), [ADR 0012](0012-per-court-calendar.md) (calendar), [ADR 0015](0015-filing-proofs-and-segregation.md) (double check), [ADR 0018](0018-deadline-channels-backward-counting-and-court-time-zones.md) (channels), [publication reviews](../domain/publication-reviews.md)

## Context

A deadline saved with a wrong fact could not be repaired: there was no way to correct, postpone or cancel it. And a
deadline could be given to a person who may not see the case. That person got a 404 and no notice, so nobody worked on
it. Both can make a lawyer lose a case.

## Decision

### 1. Three changes, each with a reason

| Change | What it does | Route |
| --- | --- | --- |
| Correct | The form of "Novo prazo" with the stored facts, and a new count by the engine | `GET`/`PUT /erp/juridico/prazos/{id}/correcao` |
| Set the date | The date of a decision or an agreement in the place of the counted one, with its ground | `GET` (preview)/`PUT …/data` |
| Cancel | Closes a deadline that should not exist | `POST …/cancelamento` |

Who: `law.cases.manage` and access to the case, the same as for the work itself (`DeadlinePolicy::change`). There is no
new permission, because whoever may create a deadline and give it to someone may already decide its date. The control is
the history, the notice to the responsible person, and the double check, which shows every change.

When: only while the deadline is in triage, assigned or in progress. A filed, completed or cancelled one is refused. A
returned filing goes back to in progress, and can change again.

A deadline never moves to another case. Its proofs, its publication and its history belong to the case. The wrong one is
cancelled and a new one is made.

### 2. The date on the screen is the date that is saved

Each request carries the fatal date the person saw (`current_fatal_deadline`). If someone else changed the deadline
meanwhile, it is refused. A correction also carries the new date of the preview (`confirmed_fatal_deadline`). If the engine
now gives another one, it is refused. The change runs in a transaction that locks the deadline.

### 3. A date set by hand is not a count

The ground is one of a closed list (`HandBasis`), each with its article: the judge gives more time (CPC art. 139, VI and
sole paragraph), just cause (223 §§1-2), suspension (221), time fixed by the judge (218 §1), calendar agreed by the
parties (191), or another one explained in the reason. A substantive deadline takes only the last: the others are about procedural time.

The trail keeps the steps of the count, marks the former due date as replaced and adds the new one with its article. The
date is never moved to the next working day: the decision may name that very day, so ActaZ shows a warning and keeps the
earlier date. A calendar change proposes nothing for such a deadline, because there is no count to repeat. Correcting it
later puts the count back.

### 4. Nothing is erased

`deadline_changes` holds, for each change, old and new dates, the former count, who and why. The system writes there too:
an accepted calendar proposal, a recalculation or cancellation after a publication review, and a portal intimation of the same
act. The reason is encrypted, because it may describe a sealed case. It is never in `activity_log` or in a notice.

Agenda, reminders, start page and lists read the deadline itself, so they follow the new date without a copy. A pending
proposal for the old dates is closed. Reminders repeat for the new date, because their key holds the date.

### 5. One rule for the responsible person

`services::deadline_assignees` is the only place that says who may answer for a deadline: an active member with
`law.cases.view` and `law.cases.manage` who may see the case. The forms (`GET /erp/juridico/prazos/responsaveis`), creation in all
its ways and "Trocar" use it.

If the chosen person only lacks access to a case that is not sealed, and the user may change the case, the form offers to
put them on the team in the same step. This is a box to tick, never automatic, because it shows them the whole case. For a sealed case the
form offers nobody else, and the refusal has the same words for a member without access and for an unknown id.

### 6. Lost access is read, not stored

A person can lose access in many ways: off the team, a higher level, a seal, another profile. A stored mark would miss one
of them. So "needs a new responsible person" is worked out each time from the current rules. It shows on top of
Prazos, on the start page, on the deadline and in its row. An hourly job (`notifications.stranded_deadlines.sweep`) tells the
people who can act, once per person and fatal date. The daily reminders go to them as well.

They are the case's lawyer, else the administrators, else anyone who works on cases, always only if they may see the case. The words are
"precisa de novo responsável", without the reason, because on a sealed case the reason would tell who has access.

### 7. No case is presumed

"Novo prazo" selects a case only when it was opened from that case (`?processo=`). Everywhere else the person chooses.
Other forms that took the first case, client or person of a list now start empty.

## Consequences

- No new webhook event: `deadline.created` now also goes out for deadlines made from a publication, a hearing or an
  examination. An integration that needs changed dates has to read the deadline again.
- "Precisa de novo responsável" costs one access check per responsible person when a list is opened.
- A deadline of a case nobody may see is told to nobody. The seal rules keep at least one member on the list.
