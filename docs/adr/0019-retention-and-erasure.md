# ADR 0019: Retention periods, pseudonymization and erasure

- **Status:** Accepted
- **Date:** 2026-12-03
- **Issue:** #105 (from #81 round 2: F5, F6, I11, H7, J6)
- **Amends:** ADR 0017 (the sealed-case view log's foreign keys, trigger and retention)

## Context

Until now nothing in ActaZ was ever deleted. The #81 legal review (round 2, decisions implemented as given) set the
periods (F5): publication text and manually entered STF texts 5 years after the case's final archiving; 0 days for
publications that match nothing and for revoked court credentials; the credential reveal log 5 years after each reveal;
the sealed-case view log 5 years after the view or after the case closes, whichever is later. A removed member must be
pseudonymized in the logs (F5 item 7, I11), a data subject's erasure request on case data is refused during the period
(LGPD Art. 7º VI), and lifting a case's secrecy needs an explicit release (F6).

Two things stood in the way:

- `sealed_case_views` is append-only through a trigger that refuses every `UPDATE` and `DELETE` (ADR 0017), and its
  foreign keys to `users` and `legal_cases` have no `ON DELETE` action, so a user or case with logged views can't be
  deleted.
- Users had no removal at all: `firm_user.active` existed, but nothing turned it off.

Behaviour: [retention.md](../domain/retention.md), [sealed-cases.md](../domain/sealed-cases.md); processing
activities: [ropa.md](../domain/ropa.md).

## Decision

1. **The view log keeps ids, not restricting foreign keys.** Migration `2026_12_04_000200` drops the foreign keys on
   `legal_case_id` and `user_id` (`firm_id` keeps its key: tenancy rule), makes `user_id` nullable and adds
   `user_pseudonym` with `CHECK (user_id IS NOT NULL OR user_pseudonym IS NOT NULL)`.

2. **The trigger allows exactly two writes, and only when asked for.** `sealed_case_views_append_only()` is replaced
   (`CREATE OR REPLACE`; the trigger itself is unchanged). Every `UPDATE` and `DELETE` is refused unless the
   transaction set `actaz.erasure = 'on'`. Even then:
   - an `UPDATE` must be the pseudonymization: `user_id` becomes `NULL`, `user_pseudonym` goes from `NULL` to a value
     starting with `usuario_removido_`, and every other column is unchanged. A pseudonym is never rewritten;
   - a `DELETE` must hit an expired row: viewed (São Paulo date) more than 5 years ago, and its case, if it still
     exists, finally archived (`status` closed/archived with `closed_on`) more than 5 years ago. The trigger re-checks
     the job's rule, so a bug in the job can't delete a row that is still within its period.

   The setting is set with `set_config('actaz.erasure', 'on', true)` inside `db::transaction`
   (`services::retention::with_erasure`). It is transaction-local, so it never stays on a pooled connection; a test
   checks that a plain `DELETE` is refused again after a run.

   Alternatives considered:
   - *A session setting alone* (the trigger trusts the flag): one forgotten `WHERE` under the flag would erase the
     log. Rejected; the flag is only the gate, the row checks are the rule.
   - *A `SECURITY DEFINER` function owned by another role*: the application connects as one role, so it would add no
     protection against the application itself and would need role management in every environment. Rejected.
   - *No flag, rule checks only*: an ordinary `DELETE` of an old row would then succeed silently from any code path.
     The flag keeps "append-only" the default and makes each erasure write explicit.
   - *Pseudonymizing only the `users` row* (no `UPDATE` on the log at all): simpler, but the log would still point at
     a person's row, and a later hard delete of that row would leave ids nobody can resolve. With `user_pseudonym` the
     log stands on its own.

3. **Five years is civil-date arithmetic, not a deadline.** `retention_ends_on(anchor) = anchor + 5 years` (jiff;
   29/02 → 28/02, as PostgreSQL's `date - interval '5 years'`), data is kept through that day, and the court calendar is
   not involved: these are LGPD storage periods, not procedural deadlines (AGENTS.md rule 5 does not apply). "Final
   archiving" is `status IN (closed, archived) AND closed_on IS NOT NULL`; a case without `closed_on`, or reopened, is
   never purged.

4. **One daily job, idempotent, counts only.** `ApplyRetention` (05:00 São Paulo) runs `services::retention::purge`
   in one transaction:
   - publication texts of cases past their period are **scrubbed, not deleted** (`raw_text`, `raw_payload`,
     `sealed_content`, `source_url` cleared, revisions deleted, `content_purged_at` set), because deleting the row would
     cascade to `publication_deadlines` and `publication_reviews`. It applies to every source, so `stf_manual` texts
     (#104) follow without their own code;
   - `activity_log` rows with `action = 'court_credential.revealed'` older than 5 years are deleted. This is the only
     deletion in the activity log, which otherwise stays append-only; the reveal log is a separate processing activity
     with its own period (F5);
   - expired view-log rows are deleted (under the trigger's checks).

   It logs four counts through `tracing`, never content and nothing in the activity log.

5. **Removing a member is a soft delete with pseudonymization** (`services::member_removal`):
   - the membership is turned off and marked `removed_at`;
   - the view log gets `usuario_removido_<uuid>`;
   - an `email` in activity metadata is replaced;
   - the member's court logins (`court_credentials.holder_user_id`, a new optional column) are hard-deleted (F5: 0 days
     "when the member leaves");
   - they leave the allow-lists, and their OAB registrations are deactivated;
   - when they have no active membership left, the `users` row itself is pseudonymized (name, e-mail, password,
     sessions) and gets `deleted_at`.

   Logs and workflow records keep their rows and ids for their own periods, so the audit trail stays complete while no
   longer naming the person (LGPD Art. 13 §4º). The global `users` row is not touched while the person still belongs to
   another firm.

6. **Erasure requests are answered by the period.** `ErasureDecision::for_case` refuses while the case is not archived
   or its period runs, and logs `lgpd.erasure_refused` with a reason code, the period's end, and the legal basis
   (Art. 7º VI; Art. 18 VI excludes data not processed on consent). After the period, the request is fulfilled by
   running the same purge for that case at once.

7. **Lifting the secrecy is two steps** (F6): record the date and the decision (encrypted; the case stays sealed), then
   confirm "Deseja liberar este processo para todo o escritório?" to unseal it. The case form no longer unseals. The
   allow-list rows stay, as before.

## Consequences

- Deleting a user or a case no longer fails because of the view log. Rows of a deleted case keep their ids and expire
  by their own date.
- Every erasure write is explicit (`with_erasure`) and checked twice: by the query and by the trigger.
- A removed member's name disappears from every page that resolves user ids, including the view-log panel, which shows
  the pseudonym.
- Credentials that are not marked with a holder are firm logins and survive a member's departure. Firms must set the
  holder on personal logins.
- `unmatched` publications (an OAB match without a case) are still stored until #107 discards them at import (F1).
- Per-document secrecy waits for documents (GED #65, Vault #59). LGPD export is #76.

## Amendment (2026-12-25, #510): two columns of the consent evidence end after six months

`contact_consents` stays append-only. Its guard now lets one more `UPDATE` through: with `actaz.erasure = 'on'`,
`ip_address` and `user_agent` both become `NULL` and no other column changes. The period is not repeated in the trigger;
`services::retention` decides which rows are past it, because an exception for an investigation or a contract is a
decision of the firm that the database cannot see.

The guard was one statement trigger, where `OLD` and `NEW` are empty, so it could not check columns (this also made the
contact-merge branch accept any `UPDATE`). `UPDATE` now has a row trigger, with the name that `sealed:rotate-keys`
disables; `DELETE` and `TRUNCATE` keep a statement trigger. Migration `2026_12_25_005040`.

## Amendment (2026-12-25, #519): the work of a removed member goes to somebody else

Until now a removed member stayed responsible for their cases, deadlines and tasks, and the pages showed `usuario_removido_…` as the name.

1. **The administrator says who takes the open work over**, for each kind that exists: cases, deadlines, tasks, agenda (appointments, hearings, expert examinations),
   obligations, opportunities, received messages. Everything except a deadline may stay "Sem responsável". A deadline needs an active member with
   `law.cases.manage`. Without an answer for each kind the server refuses the removal, also if the work came in after the dialog was opened.
2. **One transaction** (`services::member_handover`, called by `member_removal::remove`) locks the firm and the membership, hands over and removes. Two
   removals at the same time run one after the other, so work never goes to somebody who is being removed. A trigger on `deadlines` refuses an
   assignee whose membership was removed; it covers a request that assigns a deadline during the removal.
   The order of the locks is firm, membership, then the work. The first two are `FOR NO KEY UPDATE`. That is enough to make a second removal and the trigger
   wait, but not the foreign key check of a colleague who holds one of the deadlines and then writes another row of the firm. With `FOR UPDATE` the
   two waited for each other, and PostgreSQL stopped the removal with "deadlock detected" (tried with two sessions on one database). Locking the deadlines
   before the firm would only cover one table, and only the deadlines that exist at that moment.
3. **What the administrator may not see is not counted.** For each kind the dialog counts only visible cases, and says that the numbers cover only those when the
   administrator does not see every case. The hidden work goes to somebody who may already see the case: its responsible lawyer, then the allow-list, then others. If a
   hidden deadline has no such person, the removal stops with a text that names no case and no number. A hand-over never puts a person on an allow-list; the
   dialog refuses a successor who may not see one of the visible sealed cases.
4. **The history of the case** gets `legal_case.responsible_changed`, as from the form of the case, and one `legal_case.handed_over` for each person who receives its other work, with ids and numbers. The receiver gets one notification, not one for each item.
   A hand-over is not a movement of the case: stagnation alerts ignore it.
5. **Closed work keeps its person.** The name on the `users` row is now the readable "Usuário removido (3f2a)". The full pseudonym stays in
   the e-mail address of the row and in the view log, whose trigger still demands the `usuario_removido_` prefix.
6. **A suspension hands nothing over**, because it can be lifted. The page only shows the same numbers. (The database already empties the responsible person of opportunities on
   a suspension; the page says so.)
7. **A confidential case opens for the person who takes it over.** Being responsible means seeing the case, so this is allowed. The dialog says it before the
   choice is sent, and the entry in the history carries `gives_access`. A sealed case is refused, because access to it is a decision of its own. Other
   work, such as a deadline in a confidential case, needs somebody who may see the case already. Emergency access (break-glass) does not count,
   because it ends after some hours. An obligation about a confidential document needs somebody who may see the document. "Sem responsável" is refused
   for a confidential case when nobody active is left on its team, the rule of the form of the case.
8. **Nothing is taken from a colleague.** Every statement of the hand-over repeats the old person and the open state, so an item that somebody finished or
   reassigned in between stays as it is. The removal clears each reference on an obligation on its own, because the others may name a colleague.
9. **Hidden work that ends without a person** is reported to those who manage the team, without a case and without a number. Nobody else would look for it.
10. **A deadline always comes into being.** A closed case keeps the lawyer who left, and the Domicílio took this person for its deadlines. It now asks
    `deadline_assignees::can_take`; without a person the deadline waits in triage, and whoever may see the case is told, also by the reminders. An error in one
    client or in one communication is recorded there and the others go on. A communication that fails is undone with its deadline, so the next run does not
    make a second one. The task about a citation that was not confirmed goes to the lawyer of the case if they are active and may see it, otherwise to
    whoever created it.
11. **A scheduled report about the work of the removed member is paused** and keeps its filter. Without the filter it would send the work of the whole firm
    to its recipients.
12. **Members removed before this change** may still hold open work. Their row on the page of the team says so, for work that the administrator may see, and hands it
    over with the same questions and rules (`member_handover::hand_left_work_over`).
13. **Only deadlines have the trigger.** A task, a hearing or an appointment that a colleague gives to the person at the moment of the removal is still saved. A
    refusal by the database would lose the whole item for whoever creates it, and every way to create one would have to ask first. The row of point 12
    shows this work and hands it over instead.

*Not chosen:* a migration that gives the work of members removed earlier to somebody. The software can't know who that should be. *Still open:*
won or lost opportunities, which still lose their person by the trigger `clear_ineligible_opportunity_assignments`.
