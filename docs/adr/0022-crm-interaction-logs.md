# ADR 0022: CRM interaction logs

- **Status:** Accepted
- **Issue:** #37
- **Legal decisions:** [CRM legal rules](../domain/crm-legal-rules.md), rules 6, 7 and 15

Contact detail shows 20 entries per page, ordered by occurrence time and then ID, both descending. The server interprets the submitted date and time in `America/Sao_Paulo` and stores a UTC instant. `POST /erp/crm/contacts/{id}/interactions` logs an entry or appends a correction with `corrects_interaction_id`. The database binds the author to a firm membership and the correction to the same firm and contact. Each entry may be corrected once. Corrections inherit the original kind, direction, and administrative classification.

Reading the timeline requires `crm.contacts.view`. Writing requires `crm.contacts.manage`. Under EOAB art. 1º II, Collaborators can record scheduling and document intake. Outbound calls and emails qualify as administrative when designated for scheduling. Other kinds are legal. For restricted profiles, legal entries expose only kind, occurrence time, and author, and their summaries are excluded from the database projection. SupervisedLawyer keeps its existing view permission and restricted access until #40 defines the supervising lawyer requirement.

Summaries use the framework's encrypted text type and never enter validation old input, the activity log, or domain events. Contact detail inherits encrypted Inertia history and `Cache-Control: private, no-store` from [ADR 0021](0021-crm-intake-and-consent.md). Staff are asked to record only the necessary information and omit sensitive data and sealed-case details (LGPD art. 6º III).

PostgreSQL rejects edits, deletes, and truncation. Sensitive-data consent revocation uses the existing triage disposition in the same transaction. For clients and case-linked contacts, summaries are retained under LGPD art. 11 II d. For plain leads, the database permits only an irreversible removal of the encrypted summary tied to the same contact's `cleared` consent event. The contact row lock serializes revocation with logging and correction. The final erasure workflow (#113) will erase the interaction history with the contact. Opportunity linkage follows #33.

`sealed:rotate-keys` rewraps summaries under the current key, preserving metadata. An exclusive table lock protects the transactional bypass of the update trigger, following [ADR 0014](0014-sealed-cases-encryption-and-visibility.md).

`ContactInteractionLogged` carries internal IDs, direction, and the correction reference. Its activity listener records `contact.interaction_logged` in the write transaction. Follow-ups (#36) can consume successful events with direction `entrada` and no correction reference as the lead-replied signal.
