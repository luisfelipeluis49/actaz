# ADR 0025: Opportunity conflict screening

- **Status:** Accepted
- **Issue:** #114
- **Legal decisions:** [CRM legal rules](../domain/crm-legal-rules.md), rules 6 and 9. [CED arts. 19–21](https://www.oab.org.br/leisnormas/legislacao/resolucoes/02-2015) and [LGPD art. 6º III](https://planalto.gov.br/ccivil_03/_ato2015-2018/2018/lei/l13709compilado.htm).

## Data and access

An opposing party belongs to a specific opportunity. The CRM contact detail and funnel card let Administrators and AutonomousLawyers with `crm.contacts.manage` add and remove parties or run a check. SupervisedLawyers need the named supervisor and notice from #40 before they can perform legal triage. Public intake collects no opposing-party data.

The `opportunity_opposing_parties` table stores the firm, opportunity, name, and normalized name key. An ordinary case's opposing party is already stored as plain text, so the CRM uses the same representation. Staff can supply a CPF or CNPJ if known. The server validates its check digits and stores the canonical digits encrypted with `APP_KEY` alongside a firm-scoped HMAC blind index derived as in [ADR 0014](0014-sealed-cases-encryption-and-visibility.md), with a separate key label. The browser receives only whether a document was supplied. A composite foreign key binds each record to its firm's opportunity.

## Screening

The scanner compares the opportunity's opposing parties with all current and former client contacts, lead contacts that have an opportunity with a recorded opposing party, and the opposing party and linked client of each registered case. It also compares the current contact with opposing parties on other lead contacts' opportunities, even when the current opportunity has no opposing party yet. Matters of the same contact are excluded from the lead-to-lead comparison. Case and lead screening reads remain inside the current firm.

The stronger match wins per pair: equal document indexes, equal normalized names, then similar names. Names are Unicode-normalized, lowercased and stripped of accents and punctuation. Whitespace is collapsed and common trailing company suffixes are removed. For ordinary records, name similarity uses [`pg_trgm`](https://www.postgresql.org/docs/current/pgtrgm.html) at 0.6 or above. If extension installation is unavailable, the UI reports that similarity is unavailable and the check runs exact comparisons. Sealed opposing-party text is decrypted only in application memory. In-memory scoring uses the same padded word trigrams and threshold when the extension is available, keeping normalized sealed text out of SQL parameters. A lawyer with case access can see the matched case party and case link in a successful report. Other reports, including all conversion errors, group redacted results under “Possível conflito com processo sigiloso”, without names, case ids, match types, or individual fingerprints.

Domicílio provides CNPJ for registered client companies. Existing contact and case records do not have their own CPF fields, and case opposing parties have no document field. Those records are screened by name where no identifier is available. The service does not infer CPF from lawyer-representative records or pull identifiers from free text. #113 will add screening of minimal retained conflict records after a lead is erased.

## Conversion and clearance

A check runs after each addition or removal, on demand, and again before a move to Ganho. The opportunity writer takes the existing firm funnel lock, then the contact row lock for a move. Checks, clearances and opposing-party changes use the same firm lock. A blocked move returns a private, non-cacheable HTTP 409 with a pt-BR alert and keeps the check and block audit entries. It does not change the stage or convert the contact. A later attempt rereads the current matching records.

Only an Administrator or the assigned AutonomousLawyer with `crm.contacts.manage` may clear. Clearance requires a justification of at least 20 characters after trimming. The server reruns the check and compares an opaque snapshot token so any change to the set of unresolved hits requires review again. A clearance covers each unresolved hit fingerprint separately. A new hit, changed matched identity, or removed and re-added opposing party needs renewed review. An administrator who can see a sealed case may decide whether to clear after reviewing the successful check.

The `conflict_clearances` table stores the firm, opportunity, actor, timestamp, keyed fingerprints and encrypted justification. Its statement trigger rejects updates, deletes and truncation. The activity log writes counts for `opportunity.conflict_checked`, the opportunity and actor IDs for `opportunity.conflict_blocked`, and the clearance ID for `opportunity.conflict_cleared`. Names, documents, fingerprints and justification text stay out of activity metadata. Successful reports are private and non-cacheable and are loaded only when requested in the editor.

`sealed:rotate-keys` rewraps the document ciphertext, updates its blind index, and rewraps the justification under the same exclusive-lock procedure used for consent evidence. Existing fingerprints still verify while their signing keys remain in `APP_PREVIOUS_KEYS`. When an old key is retired, hits cleared only under that key require a fresh clearance.

## Routes

Base: `/erp/crm/funil/oportunidades/{id}`.

| Method and path | Action |
| --- | --- |
| `GET /partes-contrarias` | Load parties for an authorized editor |
| `POST /partes-contrarias` | Add a party and screen |
| `DELETE /partes-contrarias/{party_id}` | Remove a party and screen |
| `POST /verificacoes-de-conflito` | Screen on demand |
| `POST /liberacoes-de-conflito` | Recheck and record clearance |
| `PATCH /etapa` | Screen before winning and return 409 for unresolved hits |
