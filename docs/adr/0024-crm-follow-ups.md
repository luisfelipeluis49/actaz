# ADR 0024: CRM follow-ups as database rows and an hourly sweep

- **Status:** Accepted
- **Issue:** #36
- **Legal decisions:** [CRM legal rules](../domain/crm-legal-rules.md), rules 6 and 7, and the owner decisions on #36 (2026-12-03)

## Decision

A follow-up is a row in `follow_ups`, not a laravel-rust durable workflow, despite the issue title. An hourly scheduled job sweeps the rows. In M2 a follow-up is an **internal reminder** for the lawyer responsible for the lead, who contacts the lead by hand. Nothing is sent to the lead: no email, no WhatsApp, no outbound message. Automatic messages, with templates and an opt-out link, belong to notifications (#101, M7).

Why rows and a sweep:

- **Cancellation is a status update.** A reply, a loss or a win cancels follow-ups in the same transaction as the change, so a cancellation can't race with a send. A durable workflow would need a signal from another process, and a timer could fire between the change and the signal.
- **The cap is a constraint.** `sequence` is 1–3 and unique per opportunity, so the database itself refuses a fourth reminder (rule 7).
- **One known pattern.** The sweep follows the existing idempotent jobs in `src/jobs/` (retention, stagnation, DJEN): `on_one_runner`, `without_overlapping`, logs with counts only.
- **Reminders are visible state.** The "Follow-ups pendentes" page and the contact detail read the same rows the sweep writes.

## Schema

`follow_ups` (migration `2026_12_04_000800_create_follow_ups`): `firm_id`, `opportunity_id`, `contact_id`, `sequence` (1–3), `due_on` (a date in `America/Sao_Paulo`), `status` (`pending` → `due` → `done`, or `cancelled`), `cancel_reason` (`replied`, `lost`, `won`, `manual`, `case_opened`), `responsible_member_id`, `reminded_at`, `done_by_id`/`done_at`, `cancelled_by_id`/`cancelled_at`, and timestamps.

- A composite foreign key `(firm_id, contact_id, opportunity_id) → opportunities` keeps the contact, the opportunity and the firm consistent. Members are bound to the same firm through `firm_user`.
- Check constraints tie `done_at`/`done_by_id` to `done`, `cancel_reason`/`cancelled_at` to `cancelled`, `cancelled_by_id` to a `manual` cancellation, and `reminded_at` to `due`.
- `responsible_member_id` follows the opportunity. An `AFTER UPDATE OF responsible_member_id` trigger on `opportunities` copies the new member to the opportunity's pending and due follow-ups. That covers the edit form and the trigger that clears an ineligible member (EOAB art. 1º II, [ADR 0023](0023-crm-opportunities-and-funnel.md)). Done and cancelled rows keep the member they had.

## Scheduling

When intake creates the initial opportunity of a new lead ([ADR 0021](0021-crm-intake-and-consent.md), [ADR 0023](0023-crm-opportunities-and-funnel.md)), the same transaction creates three follow-ups. This covers the website form, the chatbot, booking and staff triage. Each is D+2, D+7 or D+15 calendar days from the request date in São Paulo, captured before intake takes the firm lock. A date that falls on a weekend or a national holiday moves to the next business day (`services::follow_ups::follow_up_dates`).

The helper only uses the national holidays of `support::deadlines` (`NonWorkingKind::Holiday`: Lei 662/1949 art. 1º, Lei 6.802/1980, Lei 14.759/2023). It ignores court calendars, Lei 5.010/1966 art. 62 days, the CPC art. 220 recess, court suspensions, and state or municipal holidays. A reminder is an office act, not a court filing. Carnaval and Good Friday don't move a reminder. The helper does no deadline math, so `RULE_VERSION` is unchanged. The tests use rule 7's own examples (08/03/2027 → 10/03, 15/03, 23/03; 12/03/2027 → 15/03, 19/03, 29/03) and Tiradentes 2027.

Opportunities added later by hand in the funnel get no follow-ups: rule 7 covers a lead who asked for service. A new matter that a member types for a known contact (#519, [ADR 0031](0031-crm-contact-deduplication.md)) is such a request, so it gets the same three (`schedule_for_new_matter`), unless a follow-up of the contact is still open: one person gets one series. Existing leads aren't backfilled, so they get no reminders.

## Sweep

`follow_ups.sweep` runs hourly (`SweepFollowUps`, `src/console/mod.rs`), per firm:

1. **Safety net.** It cancels pending and due follow-ups for a lost or won opportunity, a contact with an inbound entry that is not a correction, or a contact with a linked case in the same firm.
2. **Due.** For each pending candidate with `due_on ≤ today` (São Paulo), the update rechecks that the opportunity is open and that the contact has neither replied nor been linked to a case.

The job holds a PostgreSQL transaction-scoped advisory lock on a separate connection for the whole sweep. Another job exits if the lock is held. Each row's transition and its activity entry commit together in a separate transaction. An audit failure rolls back the affected row so a later sweep can retry it.

Each newly due follow-up writes `follow_up.due` with `recipient_member_ids`: the responsible member and assigned assistant, or every active Administrator when there is no responsible member. That is the reminder. It shows on the recipient's "Follow-ups pendentes" page, and Administrators see every follow-up of the firm, unassigned ones included.

"Replied" means the same thing everywhere: a `contact_interactions` row with `direction = 'entrada'` and no `corrects_interaction_id` (ADR 0022). `contact_interactions` has no creation time, and staff type `occurred_at` (it can be backdated). The series of a new contact began with the contact, so every entry came after it. The series of a new matter remembers the highest entry and case number of the firm at that moment (`after_interaction_id`, `after_case_id`), and only higher numbers stop it. The numbers are of the firm and not of the contact, because a merge may bring older entries of another contact.

## Cancellation

`#[listener(at_dispatch)]` listeners (`src/listeners/follow_ups.rs`) run inside the transaction of the triggering change:

- `ContactInteractionLogged` with direction `entrada` and no correction cancels every open follow-up of the contact (`replied`).
- `OpportunityLost` cancels the opportunity's follow-ups (`lost`).
- `OpportunityWon` cancels them too (`won`).

A new case, and an edit that gives a case another client, also cancel the open follow-ups of that client (`case_opened`) in the case write transaction. Another edit of a case opens nothing, so it cancels nothing (#519).

The cancellation commits or rolls back with the change (tested). It cancels `pending` and `due` rows. If the sweep marks a row due while a loss is in progress, the row lock orders the two updates, and the loss still cancels the row. Reopening an opportunity doesn't recreate follow-ups. We didn't use agenda tasks: a separately created `Task` could be orphaned by that race, any member with `agenda.manage` can edit or delete one (Collaborators included), a task has a single assignee, and there's no cancelled state.

## Done and manual cancel (rule 6)

`POST /erp/crm/follow-ups/{id}/completion` (optionally `open_interaction`, which goes to the contact's interaction form) and `POST /erp/crm/follow-ups/{id}/cancellation`. The follow-up is resolved in the firm first, so another firm's id answers 404. `FollowUpPolicy::handle` (checked again on the locked row) allows an Administrator, or the AutonomousLawyer whose membership is the responsible member. Both also need `crm.contacts.manage`. Collaborators and other lawyers get 403. Unassigned follow-ups can only be handled by Administrators. A follow-up that is no longer pending or due can't be completed or cancelled again. An active SupervisedLawyer can complete or cancel follow-ups for an opportunity they assist under its responsible lawyer. The write locks the opportunity before the follow-up and rechecks the assignment. See [ADR 0032](0032-crm-supervised-members.md).

The interface asks the lawyer to use informative wording, with no pressure, and to give the lead a clear way to opt out. The copy points to the paths that stop every remaining follow-up in one transaction: log the lead's answer as an inbound interaction, or mark the opportunity lost with `desistencia`. Manual cancellation stops one follow-up at a time (rule 7).

## Pages

- `GET /erp/crm/follow-ups` (`Erp/Crm/FollowUps`, `crm.contacts.view`) lists pending and due follow-ups, with due ones first. Each user sees the follow-ups they are responsible for or assist with. Administrators see the whole firm by default and can filter by status and by responsible member (theirs and unassigned, theirs, unassigned, or one member). The sidebar link is visible to Administrators, AutonomousLawyers, and supervised members with a supervisor and contact view permission. Other members with that permission can still open the page directly in view-only mode.
- Contact detail lists every follow-up of the contact, grouped by opportunity. Collaborators can view this list but have no actions.
- Kanban cards show the next open follow-up date, or "Follow-up pendente" when one is due. The board query computes both with correlated subqueries, so there's no N+1.
- Both pages hold contact names, so they use encrypted Inertia history and `Cache-Control: private, no-store`.

## Activity log

`follow_up.created`, `follow_up.due`, `follow_up.done` and `follow_up.cancelled`. Subject `FollowUp`. Metadata holds ids, the sequence number, the reason, and the recipient member ids, never names or text. For `case_opened`, CRM exposes only the cancelled status and the audit omits the reason and actor to protect case confidentiality, including if a case is sealed later.

## Consequences

- Notifications (#101) can send the reminders by email or in the app, and later send messages to the lead with an opt-out. They should read `due` rows and must keep the rule 7 cap and the lost-lead block.
- Lead distribution (#34) sets the opportunity's responsible member, and the trigger passes it on to the follow-ups.
- Erasure (#113) must delete `follow_ups` with the contact's opportunities.
