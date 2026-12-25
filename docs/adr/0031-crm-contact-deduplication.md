# ADR 0031 – CRM contact deduplication

## Context

Repeat submissions created multiple leads and separate reminder series for the same person. Staff also need to consolidate contacts while preserving consent evidence, interactions and existing case links.

## Decision

Intake uses the firm row lock from ADR 0023 to serialize matching and creation. A candidate belongs to the resolved firm, has an open opportunity and has neither been anonymized nor become a client by contact type or a won opportunity. Intake compares trimmed, lowercased email and Brazilian E.164 phone numbers against the existing plaintext contact fields. Email wins over phone, followed by latest interaction (falling back to contact creation) and ascending contact ID.

A match records an encrypted inbound interaction on the most recently active open opportunity and uses the existing reply event to cancel reminders. Each opted-in consent gets a new evidence row. Public handlers return the same redirect and flash regardless of a match. The chatbot accepts an optional phone at confirmation.

Administrators and lawyers authorized to erase contacts can merge within a firm. The transaction locks the firm, then both contacts in ID order and both sets of opportunities. Composite foreign keys are deferred during reassignment and checked before deleting the source. The merge guard permits contact ID changes on consent and interaction evidence with every other field preserved. Proposals, opposing parties and conflict clearances follow their opportunity IDs. The target retains populated fields and receives source values for empty fields. A client source requires a client target.

Only the oldest open opportunity's reminder series can remain pending after merge. The standard reply and case-link cancellation rules still apply. Audit events record IDs, match kind and counts without contact names or message content.

Every column that points at a contact is listed in `CONTACT_REFERENCES` (`src/services/contact_merge/references.rs`) with what the merge does to it: moved, moved when the target has none, refused, deleted or computed again. `tests/crm_dedupe/references.rs` compares the list with the database, so a new table with a contact reference fails the tests until the merge handles it (#519). Of a portal client, the merge moves requested documents, the access and the portal log, and ends the sign-ins of the source.

Each consent preserves the normalized email submitted with the grant, even when a phone match attaches the intake to a contact with a different email. The migration backfills older evidence from the contact's email at migration time. The merge preserves this address. Senders must check the active grant for the exact recipient address, and staff newsletter revocation applies to all addresses on the contact.

Repeat submissions keep the subject and message together in the encrypted interaction. As in retention, a merge checks linked case locks with `FOR SHARE SKIP LOCKED` and asks staff to retry if a case edit is in progress.
