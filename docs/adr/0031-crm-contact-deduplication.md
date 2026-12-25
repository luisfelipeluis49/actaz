# ADR 0031 – CRM contact deduplication

## Context

Repeat submissions created multiple leads and separate reminder series for the same person. Staff also need to consolidate contacts while preserving consent evidence, interactions and existing case links.

## Decision

> **Changed in #519:** what a member types no longer attaches to a known contact by itself, see "Entries typed by a member" below. The website form and the chatbot never attached (ADR 0061).

Intake uses the firm row lock from ADR 0023 to serialize matching and creation. A candidate belongs to the resolved firm, has an open opportunity and has neither been anonymized nor become a client by contact type or a won opportunity. Intake compares trimmed, lowercased email and Brazilian E.164 phone numbers against the existing plaintext contact fields. Email wins over phone, followed by latest interaction (falling back to contact creation) and ascending contact ID.

A match records an encrypted inbound interaction on the most recently active open opportunity and uses the existing reply event to cancel reminders. Each opted-in consent gets a new evidence row. Public handlers return the same redirect and flash regardless of a match. The chatbot accepts an optional phone at confirmation.

Administrators and lawyers authorized to erase contacts can merge within a firm. The transaction locks the firm, then both contacts in ID order and both sets of opportunities. Composite foreign keys are deferred during reassignment and checked before deleting the source. The merge guard permits contact ID changes on consent and interaction evidence with every other field preserved. Proposals, opposing parties and conflict clearances follow their opportunity IDs. The target retains populated fields and receives source values for empty fields. A client source requires a client target.

Only the oldest open opportunity's reminder series can remain pending after merge. The standard reply and case-link cancellation rules still apply. Audit events record IDs, match kind and counts without contact names or message content.

Every column that points at a contact is listed in `CONTACT_REFERENCES` (`src/services/contact_merge/references.rs`) with what the merge does to it: moved, moved when the target has none, refused, deleted or computed again. `tests/crm_dedupe/references.rs` compares the list with the database, so a new table with a contact reference fails the tests until the merge handles it (#519). Of a portal client, the merge moves requested documents, the access and the portal log, and ends the sign-ins of the source.

Each consent preserves the normalized email submitted with the grant, even when a phone match attaches the intake to a contact with a different email. The migration backfills older evidence from the contact's email at migration time. The merge preserves this address. Senders must check the active grant for the exact recipient address, and staff newsletter revocation applies to all addresses on the contact.

Repeat submissions keep the subject and message together in the encrypted interaction. As in retention, a merge checks linked case locks with `FOR SHARE SKIP LOCKED` and asks staff to retry if a case edit is in progress.

### Entries typed by a member (#519)

An entry with a known e-mail or phone was attached silently: the typed name was lost and the pending reminders of the other matter were cancelled, as if the person had replied. Now nothing is saved before the member decides:

- The server refuses the entry with the error `known_contact`. The page keeps the form and asks. Clients and leads count, with or without an open opportunity.
- Who has `crm.contacts.view` sees name, type and what matched, with a link to each contact. Who may only add contacts learns that one exists, without a name; a chosen contact is ignored in their request, so that trying IDs tells nothing.
- **Add the matter** (`existing_contact_id`): the contact gets a new opportunity and an internal note with everything typed, the different name included. The contact row does not change. An internal note is no reply, so the pending reminders of the other matters stay, and one person gets one series: the new matter starts its own three only when none is pending or due ([ADR 0024](0024-crm-follow-ups.md)). The server accepts only a contact that has the typed e-mail or phone, and logs `crm.contact.matter_added` with IDs only.
- A change of the e-mail or the phone takes the question away: "another person" answered for another match. The next save asks again.
- **Another person** (`another_person`): a new contact, marked as a possible duplicate in the inbox.

The check runs in the transaction of the capture, after the lock of the funnel (`capture_typed`): of two members who type the same person at once, the second is asked. The same matter sent twice for one contact is saved once. Same means the same member, text and practice area within five minutes, the first matter still open, and no consent that the first request did not have. The second request gets the answer of the first. The same holds for "another person": the contact that the same member saved within five minutes as a possible duplicate, with the same name, e-mail, phone, text and practice area, is not saved again.

### One form for mobile numbers (#519)

Meta still names many Brazilian accounts without the ninth digit (`553177770011`), while people type `(31) 97777-0011`. `comparable_phone` gives both the same form, for the match keys and for every comparison. A number of eight digits that starts with 6 to 9 is a mobile number and gets the 9; landlines start with 2 to 5 and stay as they are.

A number from Meta or from a thread always has its country code, without a `+`. Read as a typed number, `6591234567` from Singapore is (65) 99123-4567. So there are two rules, in two functions: `sender_whatsapp_phone` takes only `55…` for a Brazilian number and leaves every other one as it is; `contact_whatsapp_phone` reads what people typed, where a number without `+` may lack the country code. A foreign contact is typed with the `+` (`+65 9123 4567`) and is found when that sender writes. A lead from WhatsApp is stored with the `+` for the same reason. Every capture looks a foreign number up by its digits (at least eight), so the page also asks about a foreign contact who is typed again. The thread keeps the number exactly as Meta sent it, and answers go there.

`contacts:backfill-match-keys` remakes the keys in batches. Doubles from before are not merged: the next entry of the person is marked as a possible duplicate of both, and staff may merge them.
