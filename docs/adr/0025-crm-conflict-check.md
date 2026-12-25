# ADR 0025: Conflict screening of opportunities and cases

- **Status:** Accepted
- **Issues:** #114, #519 (the whole table, registered cases)
- **Legal decisions:** [CRM legal rules](../domain/crm-legal-rules.md), rules 6 and 9. [CED arts. 19–21](https://www.oab.org.br/leisnormas/legislacao/resolucoes/02-2015) and [LGPD art. 6º III](https://planalto.gov.br/ccivil_03/_ato2015-2018/2018/lei/l13709compilado.htm).

## Data and access

An opposing party belongs to a specific opportunity. The CRM contact detail and funnel card let Administrators and AutonomousLawyers with `crm.contacts.manage` add and remove parties or run a check. SupervisedLawyers need the named supervisor and notice from #40 before they can perform legal triage. Public intake collects no opposing-party data.

The `opportunity_opposing_parties` table stores the firm, opportunity, name, and normalized name key. An ordinary case's opposing party is already stored as plain text, so the CRM uses the same representation. Staff can supply a CPF or CNPJ if known. The server validates its check digits and stores the canonical digits encrypted with `APP_KEY` alongside a firm-scoped HMAC blind index derived as in [ADR 0014](0014-sealed-cases-encryption-and-visibility.md), with a separate key label. The browser receives only whether a document was supplied. A composite foreign key binds each record to its firm's opportunity. Adding or removing a party requires an open opportunity. The check runs under the firm lock, so closing first makes the edit return 409 until the opportunity is reopened.

## Screening

A check has a subject, an opportunity or a registered case (#519). Both have a contact (the client of a case) and
opposing parties. The scanner compares each side of the subject with eight sources. Each cell of this table is a decision,
and `tests/crm_conflicts/matrix.rs` has a test for each cell. A silent miss is the worst result (CED arts. 19–21).

| Source | The contact of the subject | The opposing party of the subject |
| --- | --- | --- |
| Contact: a current or former client, or a lead whose opportunity names an opposing party | Not compared: the same person twice is a duplicate, not a conflict ([ADR 0031](0031-crm-contact-deduplication.md)) | **Match**: the firm would act against its own client |
| Opposing party of another contact's opportunity | **Match**: the firm was asked to act against this person | Not compared: the same person is on the other side twice |
| Client of a registered case | Not compared: duplicate | **Match** |
| Opposing party of a registered case | **Match**: the firm acts against this person (missing before #519) | **Match**: rule 9 names every party to a registered case |
| Former lead (minimal record) | Not compared: duplicate | **Match** |
| Opposing party of a former lead | **Match** | Not compared |
| Former client (minimal record) | Not compared: duplicate | **Match** |
| Opposing party of a former client | **Match** | Not compared |

These never match: the contact with itself, the opportunities and cases of the same contact, the checked case with itself,
and any record of another firm. Sealed and confidential cases are compared like all others. A case without a client is
nobody's own case, so it is always compared.

The opposing party of a case is one free text. The scanner compares the whole text first, and then each person in it:
it splits at `;`, `,`, parentheses, line breaks and the word “e”, and leaves out “outro” and “outros”. A part needs two
words, and a text gives at most twelve parts.

The stronger match wins per pair: equal document indexes, equal normalized names, then similar names. Names are Unicode-normalized, lowercased and stripped of accents and punctuation. Whitespace is collapsed and common trailing company suffixes are removed. Both names must have at least two tokens and eight characters to qualify for fuzzy matching. The scanner computes padded word trigrams once per normalized name and uses the [`pg_trgm`](https://www.postgresql.org/docs/current/pgtrgm.html) threshold of 0.6. If the extension is unavailable, the UI reports that the check supports only exact comparisons. Sealed opposing-party text is decrypted for screening in application memory and never becomes a SQL parameter.

The scanner loads the actor's visible case IDs before matching. At disclosure it reads the current seal and access state of all matched cases together and holds shared case-row locks through serialization. If a case writer holds a conflicting lock, the check returns an incomplete result. A person with current access sees the matched party with the title, number and link of the case when the seal state is unchanged. The editor records one `sealed_case_views` entry per case disclosed under `crm_conflicts` ([ADR 0017](0017-strict-secrecy-and-sealed-case-view-log.md)). Hidden results form one “Possível conflito com processo restrito” entry without names, case IDs, match types, or actionable fingerprints. Conversion errors always redact sealed details.

Since #519 the rule for a hidden case is the visibility of the case (`LegalCase::visible_to`), not only its seal: a
`confidencial` case is hidden from who is not on its list, and before that the check told its opposing party's name. The
entry does not say which of the two it is. The same holds for the CRM: who saves a case may have no access to the triage.
Matches with contacts need `crm.contacts.view`, and matches with opportunities and minimal records need the right to check
opportunities. The others form one “Possível conflito com atendimento restrito” entry. The audit counts all sealed hits
as one bucket, as before.

Each row says which side matched (`side`), where (`source`) and the case, contact or minimal record with its link. All rows
of one person have the same `group`, and the screen shows the person once. A person is a contact, or, for opposing parties,
an equal name. Two contacts with the same name stay two people, because they may be homonyms.

Screening pages through candidates by ID. It stops after a two-second scan budget or when it exceeds a count limit for inputs, candidates, comparisons, documents or hits. An incomplete check returns no partial results or clearance token and blocks winning with “Verificação de conflitos não concluída.” The check audit records an incomplete outcome.

Screening uses the CPF or CNPJ of a contact (`finance_contact_documents`, decrypted in memory) and every CNPJ Domicílio links to it, in both matching directions. A number that no key opens is skipped with a warning in the log (IDs only) and the name still counts. The record of an erased contact keeps one number: the one in `finance_contact_documents`, or else a CNPJ of Domicílio. A number that is only in the older column `contacts.tax_document_encrypted` is not compared until #525 moves it to `finance_contact_documents`. Case opposing parties have no document field. Those records are screened by name where no identifier is available. The service does not infer CPF from lawyer-representative records or pull identifiers from free text. #113 will add screening of minimal retained conflict records after a lead is erased.

## Conversion and clearance

A check runs after each addition or removal, on demand, and again before a move to Ganho. The opportunity writer takes the existing firm funnel lock, then the contact row lock for a move. Checks, clearances and opposing-party changes use the same firm lock. Clearance locks the actor’s active membership before the opportunity row in the order from [ADR 0023](0023-crm-opportunities-and-funnel.md) and authorizes the current assignment under those locks. A blocked move returns a private, non-cacheable HTTP 409 with a pt-BR alert and keeps the check and block audit entries. It does not change the stage or convert the contact. A later attempt rereads the current matching records.

Only an Administrator or the assigned AutonomousLawyer with `crm.contacts.manage` may clear. Clearance requires a justification of at least 20 characters after trimming. The server reruns the check and compares an opaque snapshot token bound to the actor’s reviewable unresolved hits. A clearance covers each of those hits separately. Unresolved hidden hits continue to block the win until an authorized lawyer with case access reviews and clears them. A new hit, changed matched identity, or removed and re-added opposing party needs renewed review. An administrator who can see a sealed case may decide whether to clear after reviewing the successful check.

The `conflict_clearances` table stores the firm, opportunity, actor, timestamp, keyed fingerprints and encrypted justification. Its statement trigger rejects updates, deletes and truncation. The activity log writes post-redaction counts for `opportunity.conflict_checked` with all sealed hits counted as one bucket, the opportunity and actor IDs for `opportunity.conflict_blocked`, and the clearance ID for `opportunity.conflict_cleared`. Names, documents, fingerprints and justification text stay out of activity metadata. Successful reports are private and non-cacheable and are loaded only when requested in the editor.

`sealed:rotate-keys` rewraps the document ciphertext, updates its blind index, and rewraps the justification under the same exclusive-lock procedure used for consent evidence. Existing fingerprints still verify while their signing keys remain in `APP_PREVIOUS_KEYS`. When an old key is retired, hits cleared only under that key require a fresh clearance.

## Registered cases (#519)

Registering a case runs the same check on its client and its opposing party, and so does an edit that changes one of the
two. Merging two contacts does not check their cases again: it is one person. The case is always saved. The outcome is in `legal_cases.conflict_status`:

| Value | Meaning | Dossier |
| --- | --- | --- |
| `NULL` | Nobody checked the case: it is older than the check, or it names neither a client nor an opposing party | “Conflitos ainda não verificados.” |
| `clear` | No match in the last check | “Nenhum possível conflito na última verificação.” |
| `possible` | At least one match without a clearance | Warning above the dossier |
| `incomplete` | The check hit a limit, so it found nothing out | Warning above the dossier |
| `released` | Every match has a clearance | “Possíveis conflitos liberados com justificativa.” |

**Why the save does not wait for a reason.** The person who types a case often may not clear it, a deadline may be running,
and a restricted match cannot be shown to them at all. A gate would lose what they typed or teach them to change the name.
The warning stands for everybody who opens the case until an authorized person clears it.

The status is a reminder of the last check, not a live result: a client registered later does not change it. The matches are
never in the page. The person asks for them, and the check runs again. Whoever may edit the case may check it. An
Administrator, or the AutonomousLawyer who is responsible for the case and may edit it, may clear it, with the same
justification, snapshot and fingerprints as an opportunity. `conflict_clearances` holds an opportunity or a case, never
both. Case writes take the firm lock first; a clearance locks firm, membership and case, in the order of ADR 0023.

The log has `legal_case.conflict_checked` (counts) and `legal_case.conflict_cleared` (the ID of the clearance). They are
bookkeeping and no movement for the stagnation alerts. The erasure of a client deletes the clearances of their cases,
because a reason may name them, and sets the status of these cases back to `NULL`.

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

Base: `/erp/juridico/cases/{id}`.

| Method and path | Action |
| --- | --- |
| `POST /verificacoes-de-conflito` | Screen the case on demand and store the status |
| `POST /liberacoes-de-conflito` | Recheck and record clearance |
