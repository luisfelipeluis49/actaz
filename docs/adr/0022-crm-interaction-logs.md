# ADR 0022: CRM interaction logs

- **Status:** Accepted
- **Issue:** #37
- **Legal decisions:** [CRM legal rules](../domain/crm-legal-rules.md), rules 6, 7 and 15

Contact detail shows 20 entries per page, ordered by occurrence time and then ID, both descending. The server interprets the submitted date and time in `America/Sao_Paulo` and stores a UTC instant. `POST /erp/crm/contacts/{id}/interactions` logs an entry or appends a correction with `corrects_interaction_id`. The database binds the author to a firm membership and the correction to the same firm and contact. Each entry may be corrected once. Corrections inherit the original kind, direction, and administrative classification.

Reading the timeline requires `crm.contacts.view`. Writing requires `crm.contacts.manage`. Under EOAB art. 1º II, Collaborators can record scheduling and document intake. Outbound calls and emails qualify as administrative when designated for scheduling. Other kinds are legal. For restricted profiles, legal entries expose only kind, occurrence time, and author, and their summaries are excluded from the database projection. SupervisedLawyer keeps its existing view permission and restricted access until #40 defines the supervising lawyer requirement.

Summaries use the framework's encrypted text type and never enter validation old input, the activity log, or domain events. Contact detail inherits encrypted Inertia history and `Cache-Control: private, no-store` from [ADR 0021](0021-crm-intake-and-consent.md). Staff are asked to record only the necessary information and omit sensitive data and sealed-case details (LGPD art. 6º III).

**Accepted risk.** After a role downgrade or a revocation in another session, browser Back can restore summaries the user was authorized to see when the page loaded. The same risk applies to triage text from PR #117. Logout and revocation in the current session clear the Inertia history key. The upgrade path is a separate `no-store` JSON endpoint that rechecks access and consent when loading summaries outside Inertia history.

PostgreSQL rejects edits, deletes, and truncation. Sensitive-data consent revocation uses the existing triage disposition in the same transaction. For contacts with a won opportunity or a linked case, summaries are retained under LGPD art. 11 II d. For plain leads, the database permits only an irreversible removal of the encrypted summary tied to the same contact's `cleared` consent event. The clearing update must run in the same transaction as the revocation insert and carry that event ID in a transaction-local setting. The contact row lock serializes revocation with logging and correction. The final erasure workflow (#113) will erase the interaction history with the contact. Entries can link one of the same contact's opportunities ([ADR 0023](0023-crm-opportunities-and-funnel.md)); corrections inherit the link.

`sealed:rotate-keys` rewraps summaries under the current key, preserving metadata. An exclusive table lock protects the transactional bypass of the update trigger, following [ADR 0014](0014-sealed-cases-encryption-and-visibility.md).

`ContactInteractionLogged` carries internal IDs, direction, and the correction reference. Its activity listener records `contact.interaction_logged` in the write transaction. Follow-ups (#36) treat successful events with direction `entrada` and no correction reference as the lead-replied signal ([ADR 0024](0024-crm-follow-ups.md)).
