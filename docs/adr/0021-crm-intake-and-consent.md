# ADR 0021: CRM intake and purpose-specific consent

- **Status:** Accepted
- **Issues:** #32, #39, #112
- **Legal decisions:** [CRM legal rules](../domain/crm-legal-rules.md), rules 1–3 and 6

## Intake

`GET /erp/crm/contacts` lists contacts in the active firm. It requires `crm.contacts.view` and supports pagination and the `type`, `status`, `source`, and `q` filters. `/erp/crm/clientes` remains an alias. `GET /erp/crm/triagem` and `POST /erp/crm/contacts` require `crm.contacts.manage`. These routes register leads who requested service. Manual intake always sets `source = manual`.

The Administrator and AutonomousLawyer profiles enter legal triage. Collaborators can register basic contact information. The server discards legal fields and consent flags from the basic flow. SupervisedLawyer retains its existing permissions. The registered-intern supervisor check belongs to #40.

Leads requesting service use LGPD art. 7º V. For clients, the engagement relies on art. 7º V. The exercise of rights in proceedings relies on art. 7º VI and, for necessary sensitive data, art. 11 II d. The proceedings bases apply to that processing activity. The contact field records the service or engagement basis.

The forward migration preserves historical website checkbox timestamps as privacy acknowledgments. It backfills art. 7º V on known website service requests and client engagements. Historical manual leads without recorded provenance retain a null legal basis. The migration encrypts existing and new triage text with the application key.

## Consent evidence and revocation

The website acknowledges the privacy notice independently of two optional, unchecked opt-ins. Sensitive data supplied in triage uses art. 11 I. Newsletter opt-in uses art. 7º I. Staff quote or present the exact opt-in text to the requester and record the response and channel. Ordinary intake can proceed with both opt-ins unchecked. The notice instructs the requester to omit sensitive information without permission.

The version file in `resources/consent/` supplies the exact pt-BR text to React and Rust. A grant stores its version and SHA-256 digest of the UTF-8 text. If the copy changes, add a version file and retain the old one for audit. The server rejects grants submitted against a stale version. Lead creation, the initial funnel opportunity ([ADR 0023](0023-crm-opportunities-and-funnel.md)), consent inserts, and the `contact.created` activity run in one transaction.

Consent events store firm, contact, purpose, UTC time, capture channel, and staff actor where applicable. Web grants preserve the framework-resolved IP and browser user-agent when present, encrypted at rest. A database trigger prevents updates, deletes, and truncation. A same-firm, same-contact foreign key binds each revocation to its grant. The newest sensitive-data event determines that purpose’s status. The newest newsletter event for each normalized address determines the grant for that address. Staff see newsletter consent as active while any address has an active grant. Newsletter senders must use `active_grant_for` with the actual recipient address. Staff newsletter revocation appends evidence for every active address. See [ADR 0031](0031-crm-contact-deduplication.md) for intake and merge behavior.

The privacy page lists the resolved firm's configured public email or phone for free revocation requests. [ADR 0026](0026-public-site-identity-gate.md) requires at least one channel before website intake can open. After confirming the request and the subject's identity, anyone with `crm.contacts.manage`, including Collaborators, can record revocation from the contact detail via `DELETE /erp/crm/contacts/{id}/consents/{purpose}`. That permission lets staff honor a request as soon as they receive it. The server determines the text disposition automatically.

Revocation appends consent evidence and a text-free activity entry in one transaction and is safe to retry. For sensitive-data consent, the server keeps the triage text if the contact has a won opportunity or is linked to a case in the same firm. The disposition follows those facts, not `contact_type` ([ADR 0023](0023-crm-opportunities-and-funnel.md)). In that case, processing for the exercise of rights relies on LGPD art. 11 II d, and the event records `retained_art_11_ii_d`. For other leads, the server clears both subject and description and records `cleared`. Each grant remains available as evidence. Consent evidence retention and data-subject erasure are covered by separate milestone work.

Contact detail and triage use Inertia history encryption and send `Cache-Control: private, no-store`. The server tells Inertia to clear its history key after revocation and logout, so returning to an older encrypted entry requires a fresh request.

`sealed:rotate-keys` re-encrypts triage text and the IP and user-agent ciphertext under previous keys. It preserves plaintext evidence and all event metadata. The command briefly disables the append-only trigger inside the same transaction as the rewrap, under an exclusive table lock, and enables it before commit. A failed transaction restores the trigger and the original ciphertext.

[ADR 0022](0022-crm-interaction-logs.md) applies the same sensitive-data disposition and page protection to interaction summaries.
