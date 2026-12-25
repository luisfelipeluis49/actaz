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

While a filing waits for the double check, the open reviews of its deadline wait too: neither a calendar proposal nor a
publication review can be decided, not even discarded. If the filing is returned, the new date matters again. So the review
stays and says why it can't be decided yet.

A deadline never moves to another case. Its proofs, its publication and its history belong to the case. The wrong one is
cancelled and a new one is made.

### 2. The date on the screen is the date that is saved

Each request carries the revision of the deadline the person opened (`seen_revision`, `Deadline::revision`: a hash of the
dates and of all facts of the count). If anything of it changed meanwhile, the request is refused, also when the fatal date
is the same. The page keeps the revision from the moment it was opened. A refusal brings fresh dates but keeps what was typed for
the old ones, so a second press is refused again until the page is reloaded.

A correction also carries the new date of the preview (`confirmed_fatal_deadline`). If the engine now gives another one, it is
refused. The change runs in a transaction that locks the deadline.

A publication review (#91) follows the same rule. "Recalcular" and "Cancelar" carry the revision of the deadline that the
page showed when it was opened, and are refused if the locked deadline is another one: a judge's date set meanwhile is
never replaced by an old page. The preview gives the date in force now and whether it was set by hand. "Manter" changes
nothing and needs no revision. A calendar proposal is counted again when it is accepted, and refused if the count gives
another date than the proposal: a portal date may have reached the deadline since, without moving it.

The steps of the work (assign, start, file, approve, return) lock the deadline too and check their rule on the locked row.
A filing can't land on a deadline cancelled a moment before, and "late" is judged by the date in force. The proof is
uploaded before the lock. If the filing is refused, its file is deleted and no row is written. Approving and returning carry
the id of the proof on the screen (`proof_id`). If it is no longer the newest one, both are refused: nobody approves a file they have
not seen.

### 3. A date set by hand is not a count

The ground is one of a closed list (`HandBasis`), each with its article: the judge gives more time (CPC art. 139, VI and
sole paragraph), just cause (223 §§1-2), suspension (221), time fixed by the judge (218 §1), calendar agreed by the
parties (191), or another one explained in the reason. A substantive deadline takes only the last: the others are about procedural time.

The trail keeps the steps of the count, marks the former due date as replaced and adds the new one with its article. The
date is never moved to the next working day: the decision may name that very day, so ActaZ shows a warning and keeps the
earlier date. A calendar change proposes nothing for such a deadline, because there is no count to repeat. Correcting it
later, or recalculating it in a publication review, puts the count back. Both pages say so before the person saves.

A ciência in the Domicílio for the same act does not move a date set by hand, nor the date of a filed deadline. It also makes no
second deadline, because two open deadlines for one act are two chances to work on the wrong one. The communication is
linked to the deadline that exists, the portal date is stored as a fact, the history gets a row, and the people who can decide get a notice with
the date the portal would give. If the person corrects the deadline later, the portal date is part of the count.

**What the system counts on its own never gives more time.** The date in force can be earlier than any count, for example after
the lawyer refused a proposal of the calendar. If the count with the portal date is later, the date stays and a person is
told, in the same way. A portal date moves an open deadline by itself only to an earlier date. It is the only path that
changes a date without a person: a calendar change and a changed publication only propose.

**The person who checks knows that the date is in question.** After the double check no decision about the date is possible
any more. So `services::deadline_pending` lists what is still open: a publication review, a calendar proposal, and a
portal date that counts to an earlier day than the one in force. The page of the deadline and the dialog of the
check show it. The notices about these three go to everyone who may check a filed deadline too, except the person who
filed, and the notice of a new filing says when a decision is missing. It does not block the check: the person decides.

### 4. Nothing is erased

`deadline_changes` holds, for each change, old and new dates, the former count, who and why. The system writes there too:
an accepted calendar proposal, a recalculation or cancellation after a publication review, and a portal intimation of the same
act. The reason is encrypted, because it may describe a sealed case. It is never in `activity_log` or in a notice.

Agenda, reminders, start page and lists read the deadline itself, so they follow the new date without a copy. A pending
proposal for the old dates is closed. Reminders repeat for the new date, because their key holds the date.

When a deadline is cancelled by hand and no other live deadline came from its publication, the publication goes back to the inbox:
the wrong deadline is gone, but the act still needs one. A publication the court itself cancelled stays closed. A cancelled
deadline is shown as cancelled in the Domicílio and in a filing package, and a new package can't be made for it.

### 5. One rule for the responsible person

`services::deadline_assignees` is the only place that says who may answer for a deadline: an active member with
`law.cases.view` and `law.cases.manage` who may see the case (`LegalCase::lastingly_visible_to`). An emergency access of some hours is not
enough, because it ends long before the deadline. The forms (`GET /erp/juridico/prazos/responsaveis`), creation in all
its ways and "Trocar" use it. Hearings and examinations need less: `can_open`, an active member who may see the case.

If the chosen person only lacks access to a case that is not sealed, and the user may change the case, the form offers to
put them on the team in the same step. This is a box to tick, never automatic, because it shows them the whole case. For a sealed case the
form offers nobody else, and the refusal has the same words for a member without access and for an unknown id. Whoever sees the
case only by an emergency access can't add anybody (`LegalCasePolicy::manage_access`, ADR 0064), so a visit of some hours never
becomes a permanent access of someone else.

### 6. Lost access is read, not stored

A person can lose access in many ways: off the team, a higher level, a seal, another profile. A stored mark would miss one
of them. So "needs a responsible person" is worked out each time from the current rules. It is true for an open deadline whose
person can no longer do the work, and for one that never had a person. It shows on top of Prazos (the nearest five, with a link
to all of them, `?needs_assignee=true`), on the start page (the number of all, not only of the listed ones), on the deadline and in
its row. An hourly job (`notifications.stranded_deadlines.sweep`) tells the people who can act, once per person and fatal date. The
daily reminders go to them as well. A deadline the Domicílio makes without a person is announced at once.

The people who can act are chosen by what they can do, not by what they can see: the case's lawyer, else the
administrators, else anyone else, each only if they could take the deadline themselves. A person who still sees the case but may no longer
work on deadlines keeps hearing of it, but never alone. Only if nobody in the firm could take it, it goes to whoever sees the case. The
words are "precisa de responsável", without the reason, because on a sealed case the reason would tell who has access.
When nobody in the firm could take it, those who see the case hear it, and the managers of the team get a notice without the case:
somebody has to be given access.

### 7. No case is presumed

"Novo prazo" selects a case only when it was opened from that case (`?processo=`). Everywhere else the person chooses.
Other forms that took the first case, client or person of a list now start empty.

## Consequences

- No new webhook event: `deadline.created` now also goes out for deadlines made from a publication, a hearing or an
  examination. An integration that needs changed dates has to read the deadline again.
- "Precisa de responsável" costs one access check per responsible person when a list is opened.
- Lists that are cut (the public API, 100 rows, and the assistant's tool, 30) give the open deadlines first, the nearest on top, and say
  how many there are (`services::deadline_listing`). Before, they gave the oldest rows, so a busy firm saw only closed work.
- A deadline of a case nobody may see is told to nobody. The seal rules keep at least one member on the list.
