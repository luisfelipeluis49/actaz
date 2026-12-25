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
| Opposing party of a registered case | **Match**: the firm acts against this person (missing before #519) | **Match**: rule 9 names every party to a registered case. Not for a [frequent opposing party](#frequent-opposing-parties-519) |
| Former lead (minimal record) | Not compared: duplicate | **Match** |
| Opposing party of a former lead | **Match** | Not compared |
| Former client (minimal record) | Not compared: duplicate | **Match** |
| Opposing party of a former client | **Match** | Not compared |

These never match: the contact with itself, the opportunities and cases of the same contact, the checked case with itself,
and any record of another firm. Sealed and confidential cases are compared like all others. A case without a client is
nobody's own case, so it is always compared.

An opposing party is free text that may name several people, on a case, on an opportunity and in a minimal record. The
scanner compares the whole text first, and then its parts (`party_names.rs`, `party_names/scanner.rs`), the stronger
separator first. Each part is compared before it is split again, so “Comércio e Serviços Aurora Ltda; João Lima”
compares the company under its full name. There is no limit on the number of parts: a dropped name would be a silent
miss.

1. `;`, `|`, `•` and line breaks.
2. Marks of a list: “1)”, “1.”, “1 -”, “a)”, “II)”.
3. What stands in no name:
   - `,`, `:`, brackets, `/`, `\`, a tab, and `·`, `*`, `_` or `>` between spaces;
   - “e/ou”, “vs”, “versus”, a small “v.”, “c/”, “c/c”, “s/m”, “em face de”, “bem como”, “assim como”, “junto com”,
     “juntamente com”;
   - “representado por” and “assistido por” (also with “seu sócio” or “sua mãe”), “na pessoa de”, “esposa de”,
     “viúva de”;
   - “sucessor de”, “sucedida por”, “incorporada por”, “atual”, “antiga” or “nova denominação de”, “nome fantasia”,
     “também conhecido como”;
   - a document and its number, as in a petition: “CPF nº 123.456.789-00”, “CNPJ”, “RG”, “CNH”, “OAB/SP 123.456”,
     “inscrito no CPF”, “portador do RG”, or the number of a CPF or CNPJ alone. The number is dropped. “RG Transportes”
     has no number and stays a name, and “CPFL Energia” too. “Com sede” separates as well.
4. “e”, “ou”, `&`, `+`, “x” and “ - ”. They also stand inside names, so up to three neighbours are compared together too:
   “Reis & Lima” in a longer list stays one of the names.
5. “contra”, “filho de”, “sua esposa”, “e esposa”, a nationality or a civil status (“brasileiro”, “casado”),
   “residente”, and a full stop after a word of four letters or more. Up to three neighbours are compared together here
   too, so “Café Brasileiro”, “Regina Casado” and “Ação Contra a Fome” are still found.

A relation word before “de”, “do” or “da” belongs to the name: “representado por Filhos de Gandhi”.

A `/`, `&` or `+` without spaces separates when both sides have two or more letters: “João Lima/Ana Reis” is two people,
and “S/A”, “C&A” and “0001/2026” stay whole. A hyphen without spaces never separates (“Maria-José”).

- A short or common part (“C&A”, “99 Tecnologia”, “Transportes e Logística”) is compared with equal names only.
- A part that names nobody is left out: “outros”, “réu”, “casado”, the number of a list. Next to a separator of the
  fourth group, half of a company name is left out too: “Serviços” in “Aurora Comércio e Serviços”, “Cia” in “Souza &
  Cia”. Without this rule two companies of that kind would always match each other.
- A text that names nobody at all, such as “-”, “Ltda.”, “N/A”, “Não informado”, “Em apuração” or only the number of a
  document, is no opposing party. The page says that this party was not compared, and never “no conflict”. With a CPF or
  CNPJ it is compared by that number. A text that ends in “Ltda.”, “S.A.” or the like is a company, whatever its words
  say (“Polo Ltda.”).

These lists are **not** split, and only their whole text is compared:

- names one after the other without a separator, “com”, “esposa” without “e”, “sua”, “de” or a comma beside it, and marks
  above 50;
- a capital “V.”, which is an initial (“João V. Lima”);
- a full stop after a short word or a short form, because “Dr. João”, “Av. Brasil”, “Cia. Aurora” and “Ltda. Aurora” are
  one name. So “Aurora Peças Ltda. João Lima” is not split either.

A company with one common word (“Transportes”) beside an “e” is not found either, nor one with general words only after
“contra” or a full stop (“João Lima contra Transportes e Logística S.A.”).

A title before a name is taken off, and both forms are compared: “Espólio de João Lima”, “Herdeiros de Ana Reis”, “Massa
falida de Aurora Peças Ltda”, “Sr. João Lima”. This holds for a text that names one person and for the name of a contact
too, so the contact “Espólio de João Lima” is found from the party “João Lima”.

The stronger match wins per pair: equal document indexes, equal normalized names, then similar names. Names are Unicode-normalized, lowercased and stripped of accents and punctuation. Whitespace is collapsed and common trailing company suffixes are removed. Both names must have at least two tokens and eight characters to qualify for fuzzy matching. The scanner computes padded word trigrams once per normalized name and uses the [`pg_trgm`](https://www.postgresql.org/docs/current/pgtrgm.html) threshold of 0.6. If the extension is unavailable, the UI reports that the check supports only exact comparisons. Sealed opposing-party text is decrypted for screening in application memory and never becomes a SQL parameter.

The scanner loads the actor's visible case IDs before matching. At disclosure it reads the current seal and access state of all matched cases together and holds shared case-row locks through serialization. If a case writer holds a conflicting lock, the check returns an incomplete result. A person with current access sees the matched party with the title, number and link of the case when the seal state is unchanged. The editor records one `sealed_case_views` entry per case disclosed under `crm_conflicts` ([ADR 0017](0017-strict-secrecy-and-sealed-case-view-log.md)). Hidden results form one “Possível conflito com processo restrito” entry without names, case IDs, match types, or actionable fingerprints. The refusal of a win always redacts sealed details. To a person who may see the sealed case it says “Possível conflito com processo sigiloso”, and that “Verificar conflitos” shows it.

Since #519 the rule for a hidden case is the visibility of the case (`LegalCase::visible_to`), not only its seal: a
`confidencial` case is hidden from who is not on its list, and before that the check told its opposing party's name. The
entry does not say which of the two it is. The same holds for the CRM: who saves a case may have no access to the triage.
Matches with contacts need `crm.contacts.view`, and matches with opportunities and minimal records need the right to check
opportunities. The others form one “Possível conflito com atendimento restrito” entry. The audit counts all sealed hits
as one bucket, as before.

Each row says which side matched (`side`), where (`source`) and the case, contact or minimal record with its link. All rows
of one person have the same `group`, and the screen shows the person once. A person is a contact, or, for opposing parties,
an equal name. Two contacts with the same name stay two people, because they may be homonyms.

Screening pages through candidates by ID. The guard of daily work is the time: five seconds
(`CRM_CONFLICT_TIME_LIMIT_MS`), because other intakes of the firm wait for the lock. The other limits only stop a firm of a
size that nobody planned for: 200,000 rows for each source (`CRM_CONFLICT_MAX_ROWS`), 20 million pairs of names, 200,000
documents and 10,000 matches. Before, one limit of 10,000 rows was shared by all eight sources, so an ordinary firm never
got an answer. A firm with 10,000 cases, 5,000 clients and 5,000 leads has about 45,000 names. The whole check took 2.8
to 3.9 seconds with the program that CI builds, which is not optimized, on a busy development machine, and at most 15 MB of
memory. Optimized code reads the names in 0.3 seconds. The whole check was not measured with an optimized program. The production server is small, so the limit leaves room.

An incomplete check returns no partial results or clearance token and blocks winning with “Verificação de conflitos não
concluída.” Any error during the check has the same outcome, and the log gets the IDs and the error code of the database
without values. So a check never stops the saving of a case.

A stored name or number that no key opens is skipped, with a warning in the log (IDs only). Everybody else is compared,
and the page says that one record could not be compared. Nobody knows whom that record names, so it also refuses every win
in the firm until support repairs it. The refusal says so. A clearance does not help, because there is no match to clear.

`Subject::from(&contact)` checks somebody without an opportunity, before the office takes them as a client. It compares only
the person, not the opposing parties of their matters, and its result cannot be cleared: a clearance belongs to an
opportunity or a case. The log entry is `contact.conflict_checked`.

Screening uses the CPF or CNPJ of a contact (`finance_contact_documents`, decrypted in memory) and every CNPJ Domicílio links to it, in both matching directions. The record of an erased contact keeps one number: the one in `finance_contact_documents`, or else a CNPJ of Domicílio. A number that waits for a person in the older column `contacts.tax_document_encrypted` ([ADR 0096](0096-client-registration-and-document.md)) is not compared: it is wrong, or differs from the one in use. Case opposing parties have no document field. Those records are screened by name where no identifier is available. The service does not infer CPF from lawyer-representative records or pull identifiers from free text. #113 will add screening of minimal retained conflict records after a lead is erased.

## Frequent opposing parties (#519)

A bank or the INSS stands against a firm in case after case. A warning on each new one teaches people to stop reading
warnings, so the owner decided that a firm may mark such a party. Companies and public bodies only: a CPF is not accepted.
`frequent_opposing_parties` holds the name, its key, an optional CNPJ (encrypted with a firm-scoped blind index), who
marked it, when and why. The reason is free text and is encrypted. `sealed:rotate-keys` covers both.

A mark changes **one cell** of the table: the opposing party of the subject against the opposing party of a registered
case. The party as a contact, lead, client, former client or client of a case warns as before.

- Only the equal normalized name or the equal CNPJ is marked, never a similar name. In a text with several parties only the
  marked one is silent. “Banco Aurora e outros” is silent, “Banco Aurora e Serviços” and “Banco Aurora Leasing” are not. A
  similar pair of which only one side is marked still warns.
- A CNPJ identifies a party of the subject only when its text names one party. Case opposing parties have no document.
- The result says “Banco Aurora é parte contrária frequente: 12 processos não geram aviso”, without numbers or titles.
  Only cases that the reader may see are counted, and a sealed one is logged as viewed.
- A case saves only the status of its check, without counts. Its dossier names the frequent parties among its own opposing
  parties (“processos contra essa parte não geram aviso”), so that a new case is not silent about them either.
- A mark is made from a row with an equal name, by who may clear the conflicts of that opportunity or case. A name that
  only a sealed or confidential record holds cannot be marked, because the whole firm sees the list. The list, **Partes
  frequentes**, is for Administrators and AutonomousLawyers with `crm.contacts.manage`, who may also undo a mark.
- A mark changes no fingerprint, so an earlier clearance stays. Without the mark the warning is back at the next check.
  The stored status of a case changes only at its next check.
- The log has `frequent_party.marked` and `frequent_party.unmarked` with the id of the mark and never the name.

## Conversion and clearance

A check runs after each addition or removal, on demand, and again before a move to Ganho. The opportunity writer takes the existing firm funnel lock, then the contact row lock for a move. Checks, clearances and opposing-party changes use the same firm lock. Clearance locks the actor’s active membership before the opportunity row in the order from [ADR 0023](0023-crm-opportunities-and-funnel.md) and authorizes the current assignment under those locks. A blocked move returns a private, non-cacheable HTTP 409 with a pt-BR alert and keeps the check and block audit entries. It does not change the stage or convert the contact. A later attempt rereads the current matching records.

"Tornar cliente" on the invoicing screen (#519) runs the same check, under the same lock, on every open opportunity of the lead. `Report::win_refusal` decides for both, so an unresolved match, an unfinished check and a record that cannot be read stop it exactly as they stop Ganho, with the same sentence. It needs the right to move a deal to Ganho.

A lead with no open opportunity is refused and sent to open one. A contact can be screened alone (`Subject::Contact`), but that is not enough here: nobody has said who the other side is, and a match could never be released, because `conflict_clearances` belongs to one opportunity or one case. See ADR [0039](0039-consolidated-invoicing.md).

Only an Administrator or the assigned AutonomousLawyer with `crm.contacts.manage` may clear. Clearance requires a justification of at least 20 characters after trimming. The server reruns the check and compares an opaque snapshot token bound to the actor’s reviewable unresolved hits. A clearance covers each of those hits separately. Unresolved hidden hits continue to block the win until an authorized lawyer with case access reviews and clears them. A new hit, changed matched identity, or removed and re-added opposing party needs renewed review. An administrator who can see a sealed case may decide whether to clear after reviewing the successful check.

The `conflict_clearances` table stores the firm, opportunity, actor, timestamp, keyed fingerprints and encrypted justification. Its statement trigger rejects updates, deletes and truncation. The activity log writes post-redaction counts for `opportunity.conflict_checked` with all sealed hits counted as one bucket, the opportunity and actor IDs for `opportunity.conflict_blocked`, and the clearance ID for `opportunity.conflict_cleared`. Names, documents, fingerprints and justification text stay out of activity metadata. Successful reports are private and non-cacheable and are loaded only when requested in the editor.

`sealed:rotate-keys` rewraps the document ciphertext, updates its blind index, and rewraps the justification under the same exclusive-lock procedure used for consent evidence. Existing fingerprints still verify while their signing keys remain in `APP_PREVIOUS_KEYS`. When an old key is retired, hits cleared only under that key require a fresh clearance.

## Registered cases (#519)

Registering a case runs the same check on its client and its opposing party, and so does an edit that changes one of the
two. The edit reads the case again under the lock, so two edits at once leave the status of the parties that stay. Merging
two contacts gives the moved cases another client, with other names and documents. The outcome of their last check says
nothing any more, so it goes back to `NULL` (`legal_case.conflict_reset` in the log), and the page of the case asks for a
new check. A clearance given before does not cover the new client. The case is always saved. The outcome is in
`legal_cases.conflict_status`:

| Value | Meaning | Dossier |
| --- | --- | --- |
| `NULL` | Nobody checked the case: it is older than the check, or it names neither a client nor an opposing party | “Conflitos ainda não verificados.” |
| `NULL` after a merge | The client was merged into another contact | Notice above the dossier: “Verifique os conflitos novamente” |
| `clear` | No match in the last check | “Nenhum possível conflito na última verificação.” |
| `partial` | No match, but a record could not be read or the opposing party is no name; or no open match, but the opposing party of the case itself could not be read (#519) | “Nenhum conflito em aberto no que foi comparado, mas algo ficou de fora.” |
| `possible` | At least one match without a clearance | Warning above the dossier |
| `incomplete` | The check hit a limit or failed, so it found nothing out | Warning above the dossier |
| `released` | Every match has a clearance | “Possíveis conflitos liberados com justificativa.” |

**Why the save does not wait for a reason.** The person who types a case often may not clear it, a deadline may be running,
and a restricted match cannot be shown to them at all. A gate would lose what they typed or teach them to change the name.
The warning stands for everybody who opens the case until an authorized person clears it.

The status is a reminder of the last check, not a live result: a client registered later does not change it. The matches are
never in the page. The person asks for them, and the check runs again. Whoever may edit the case may check it. An
Administrator, or the AutonomousLawyer who is responsible for the case and may edit it, may clear it, with the same
justification, snapshot and fingerprints as an opportunity. The fingerprints of a case hold its client: a reason given for
one client says nothing about the next, so a new client needs a new clearance. `conflict_clearances` holds an opportunity or a case, never
both. Case writes take the firm lock first; a clearance locks firm, membership and case, in the order of ADR 0023.

The log has `legal_case.conflict_checked` (counts) and `legal_case.conflict_cleared` (the ID of the clearance). The page
of the case gets neither, because the counts include cases that the reader may not know of. The entries are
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
| `POST /partes-frequentes` | Recheck and mark a party that a row offers |
| `PATCH /etapa` | Screen before winning and return 409 for unresolved hits or an unreadable record |

Base: `/erp/juridico/cases/{id}`.

| Method and path | Action |
| --- | --- |
| `POST /verificacoes-de-conflito` | Screen the case on demand and store the status |
| `POST /liberacoes-de-conflito` | Recheck and record clearance |
| `POST /partes-frequentes` | Recheck and mark a party that a row offers |

The list of marks is `GET /erp/crm/partes-frequentes`; `DELETE /erp/crm/partes-frequentes/{id}` undoes one.
