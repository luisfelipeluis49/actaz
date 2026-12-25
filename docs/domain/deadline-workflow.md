# Deadline work workflow (#29)

Before #29 a deadline became *cumprido* when anyone with `law.cases.manage` clicked "Marcar como cumprido". Now it
goes through an explicit state machine, with a mandatory filing proof (comprovante de protocolo) and a double-check by
a second user. Architecture and storage decisions: [ADR 0015](../adr/0015-filing-proofs-and-segregation.md).
Engine and dates: [deadlines.md](deadlines.md). Sealed cases: [sealed-cases.md](sealed-cases.md).

## 1. States and transitions

`deadlines.workflow_status` (`WorkflowStatus` in `src/models/deadline_workflow.rs`; the transitions are in
`src/services/deadline_workflow.rs`):

| Status | pt-BR | Meaning |
| --- | --- | --- |
| `triage` | Em triagem | Created without an assignee (e.g. from a publication, #27). |
| `assigned` | Atribuído | A lawyer is responsible; work not started. |
| `in_progress` | Em andamento | The assignee is working on it. |
| `filed` | Protocolado | Filed in court with proof; waits for the double-check. |
| `completed` | Cumprido | A second user checked the proof. Only now is `completed_at` set. |

```text
triage ──assign──▶ assigned ──start──▶ in_progress ──file (proof)──▶ filed ──approve (2nd user)──▶ completed
                                            ▲                          │
                                            └────────return (reason)───┘
```

| From | Action | To | Who | Route |
| --- | --- | --- | --- | --- |
| `triage` | assign | `assigned` | `law.cases.manage` | `POST /erp/juridico/prazos/{id}/atribuicao` |
| `assigned` | reassign | `assigned` | `law.cases.manage` | same |
| `in_progress` | reassign | `in_progress` | `law.cases.manage` | same |
| `assigned` | start | `in_progress` | the assignee, with `law.cases.manage` | `POST …/inicio` |
| `in_progress` | file | `filed` | `law.cases.manage` (recorded as the filer) | `POST …/protocolo` (multipart) |
| `filed` | approve | `completed` | `law.deadlines.double_check`, **not the filer** | `POST …/conclusao` |
| `filed` | return | `in_progress` | `law.deadlines.double_check`, **not the filer** | `POST …/devolucao` |

Every other pair (for example starting from triage, filing from assigned, reassigning a filed deadline, anything on a
completed deadline) is refused with a pt-BR validation error on the `workflow` field, never a 500. The whole
status × action table is unit tested (`models::deadline_workflow::tests`), and the HTTP paths in `tests/deadline_workflow/`.

Rules worth spelling out:

- **Reassignment** keeps the status, except `triage`, which moves to `assigned`. A `filed` deadline can't be
  reassigned: return it first.
- **The assignee** must be an active member of the firm, hold `law.cases.view` and `law.cases.manage` (otherwise they
  could never start or file), and be able to see the case. One rule for creation and reassignment
  (`services::deadline_assignees`, #519), see section 8.
- **Only the assignee starts.** Anyone with `law.cases.manage` may file (e.g. a colleague who files on the assignee's
  behalf); the filer is recorded on the proof.
- **Segregation of duties.** The reviewer (approve *or* return) must not be the user who uploaded the current proof.
  This is enforced in `services::deadline_workflow::approve / return_to_work`, for every profile, the Administrator included;
  the UI only mirrors it.
- **Order of checks** on every endpoint: the deadline must be the firm's and its case visible to the user (otherwise
  404), then the permission (otherwise 403), then input validation, then the state and segregation rules (pt-BR
  validation errors).
- **Older rows** (before the migration) were backfilled: `completed` when `completed_at` was set, `assigned` with an
  assignee, `triage` otherwise. Rows created by factories or other code with a NULL column are read the same way by
  `Deadline::workflow()` and by the list filter (`deadline_workflow::status_condition`).
- **Two people at once (#519).** Every action reads the deadline again, locked, and checks the table above on that row.
  A page opened before a cancellation or a filing changes nothing. "Late" is judged by the fatal date in force. The proof
  file is uploaded first and deleted when the filing is refused, so no proof stays without its filing. Approving and
  returning send the proof that was on the screen (`proof_id`); a newer one needs a look of its own.
- **Cancelled deadlines (#91)** are closed: a deadline is open when `completed_at IS NULL AND cancelled_at IS NULL`.
  Every action on a cancelled deadline is refused.

## 2. Filing: mandatory proof

The filing form needs all three:

1. **The receipt file** (comprovante de protocolo): PDF, JPEG or PNG, at most 5 MB. The type is read from the file's
   content (magic bytes, the framework's `mimes` rule), not from its name or the browser's claim, so a text file
   renamed `.pdf` is refused.
2. **The protocol number** (up to 100 characters).
3. **The filing date and time**, entered in Brasília time (`America/Sao_Paulo`). It can't be in the future (one minute
   of tolerance for clock drift).

If the filing day is **after the fatal date**, the filing is still accepted. The page shows a warning, the proof is
badged "Após o prazo fatal", and the `deadline.filed` log row has `after_fatal_deadline: true`. It is not blocked
because the lawyer may know of something the system doesn't (a suspension not yet in the court calendar, a system
outage), and the reviewer must look at it in the double-check.

The legal basis for "the day counts until midnight":

- CPC Art. 213: "A prática eletrônica de ato processual pode ocorrer em qualquer horário até as 24 (vinte e quatro)
  horas do último dia do prazo." Parágrafo único: "O horário vigente no juízo perante o qual o ato deve ser praticado
  será considerado para fins de atendimento do prazo."
- Lei 11.419/2006 Art. 3º: "Consideram-se realizados os atos processuais por meio eletrônico no dia e hora do seu
  envio ao sistema do Poder Judiciário, do que deverá ser fornecido protocolo eletrônico." Parágrafo único: "Quando a
  petição eletrônica for enviada para atender prazo processual, serão consideradas tempestivas as transmitidas até as
  24 (vinte e quatro) horas do seu último dia."
- Lei 11.419/2006 Art. 10 §1º: filings "serão considerados tempestivos os efetivados até as 24 (vinte e quatro) horas
  do último dia".

(planalto.gov.br, read 2026-12-03.) Since #103 (G1) the filing day is read in **the court's local time**, as Art. 213
parágrafo único requires: the unit's `time_zone`, else its parent units', else the court's, else `America/Sao_Paulo`
(`models::court::time_zone_for`; an invalid IANA name is skipped). Seeded: every court on `America/Sao_Paulo`, the
TRF3's Turma Regional de Mato Grosso do Sul (`trf3-turma-ms`) on `America/Campo_Grande`. Example: fatal Mon 15/06/2026
in Campo Grande, filed at 00h30 of 16/06 in São Paulo (23h30 of 15/06 there) → on time. The warning and the
`deadline.filed` log row name the zone (`time_zone`). The planalto page of the CPC carries a "Vide Lei nº 15.479, de
2026" note that was not checked.

## 3. Double-check (dupla checagem)

The reviewer opens the deadline, downloads the proof, and either:

- **confirms** with the checkbox "Conferi o comprovante: o processo, a peça e o protocolo correspondem a este prazo"
  (required): the proof is marked `approved`, the deadline becomes `completed` and `completed_at` is set. The log gets
  `deadline.double_checked` and, as before #29, `deadline.completed`, so the agenda, the case page and reports read
  completions the same way; or
- **returns** it with a required reason (5–1000 characters), e.g. wrong document: the proof is marked `returned` with
  the reason, and the deadline goes back to `in_progress`. A new filing adds a new proof; old ones are kept.

While a decision about the date is open, the page and this dialog say so (`services::deadline_pending`, #519): a publication review,
a calendar proposal, or a portal date that counts to an earlier day. After the check the date can't change any more, so the reviewer returns the
filing if the date is wrong. The reviewers get the notices about these questions too.

`POST /erp/juridico/prazos/{id}/conclusao` is the route #24 used for one-click completion. It keeps its path and now
means "approve the filing" (the spec of #29 mentioned `/cumprimento`, but the code always used `/conclusao`).

## 4. Files

- Stored on the private disk `filing_proofs` (`storage/app/filing-proofs`, no HTTP mount) under
  `firms/{firm_id}/deadlines/{deadline_id}/{random ulid}.{pdf|jpg|png}`. The client's filename is never used or stored.
- `filing_proofs (firm_id, deadline_id, uploaded_by_id, protocol_number, filed_at, disk, storage_path, size, mime,
  sha256, is_encrypted, review_status, reviewed_by_id, reviewed_at, return_reason, timestamps)`. `size`, `mime` and
  `sha256` describe the plaintext file.
- **Sealed case:** the file bytes are encrypted with the framework encrypter (`APP_KEY`), stored as `{ulid}.bin`; the
  protocol number and the return reason are encrypted too (`is_encrypted = true`). Members read them decrypted.
  Proofs follow their case, like its publications: sealing a case later re-encrypts its existing proofs (new `.bin`
  file, old plaintext file deleted), and unsealing writes them back in plain (`filing_proofs::reseal_for_case`, which
  `services::case_sealing` runs in the transaction of `LegalCase::write_text`).
- **Download:** `GET /erp/juridico/prazos/{id}/comprovantes/{proof_id}` (policy `FilingProofPolicy::view`,
  `law.cases.view`, plus case visibility). The proof must belong to that deadline and firm, otherwise 404. The response
  is `Content-Disposition: attachment` with a neutral name (`comprovante-protocolo-{deadline}-{proof}.pdf`),
  `X-Content-Type-Options: nosniff` and `Cache-Control: private, no-store`.

## 5. Audit log

Changes of the dates (#519) add `deadline.corrected`, `deadline.date_set` and `deadline.cancelled`, with the old and the
new dates and the id of the history row, never the reason.

Actions: `deadline.assigned`, `deadline.started`, `deadline.filed`, `deadline.double_checked`, `deadline.returned`,
`deadline.completed`. Metadata holds ids and states only: `legal_case_id`, `from`, `to`, plus `assignee_id` /
`previous_assignee_id`, `filing_proof_id`, `filed_by_id`, `after_fatal_deadline`. Never the protocol number, the return
reason, file names or contents, or case text.

`deadline.handed_over` (`from_user_id`, `to_user_id`, `legal_case_id`) is written when the assignee is removed from the firm and somebody else takes the
deadline over (#519, ADR 0019). The state does not change. A trigger refuses a removed member as the assignee.

## 6. UI

- **Prazos** (`/erp/juridico/prazos`): new "Etapa" column and filter (`?workflow_status=`). The deadline title links to
  its page. The "Marcar como cumprido" button is gone.
- **Prazo** (`/erp/juridico/prazos/{id}`, `Erp/Law/Deadlines/Show`): case and dates, the five steps (current step has
  `aria-current="step"`), and only the actions allowed for the current user: assign/reassign, start, the filing form
  (labelled file input, errors linked with `aria-describedby`), and the double-check (confirm or return with reason).
  The filer sees a note that someone else must check. Proof history with download links and review outcome.

## 7. Permissions

| Permission | Seeded for | Used for |
| --- | --- | --- |
| `law.cases.view` | all profiles | the deadline page and proof downloads |
| `law.cases.manage` | Administrator, Autônomo, Supervisionado | assign, start, file |
| `law.deadlines.double_check` (new) | Administrator, Autônomo | approve or return a filing |

## 8. Changing a deadline, and who answers for it (#519)

Decisions and reasons: [ADR 0097](../adr/0097-changing-a-deadline.md).

| Change | Status it needs | Who | What stays |
| --- | --- | --- | --- |
| Correct the facts and count again | `triage`, `assigned`, `in_progress` | `law.cases.manage`, sees the case | old dates and the old count, in `deadline_changes` |
| Set the date of a decision | same | same | the count, in the trail; the date never moves by itself |
| Cancel | same | same | the row, its proofs and its history |

- The status and the responsible person do not change with the date.
- Each change needs a reason (5 to 1000 characters), encrypted at rest and shown to whoever sees the deadline.
- The double check shows the changes of the dates beside the proof, so the second person knows that the date is not the
  first one.
- The responsible person gets a notice, unless they made the change.
- Each form carries the revision of the deadline it was opened on (`seen_revision`). If the dates or any fact changed meanwhile,
  it is refused until the page is reloaded.
- **Nobody responsible, or lost access:** a deadline without a responsible person, or whose person can no longer see the case (an emergency access does
  not count) or work on deadlines, asks for someone on Prazos, on the start page and on its own page. An hourly check sends one notice to the
  people who can take it or give it to someone. A filed deadline waits for the double check and does not ask.
- **Reviews of a filed deadline** (calendar or publication) wait for the double check. They can be decided after it was
  returned.
- **A cancelled deadline** sends its publication back to the inbox when no other live deadline came from it.
- **From the Domicílio:** the lawyer of the case is responsible if they can do the work. If not, the deadline is made in triage and the people who can take it get a notice at once.

## 9. The publication of a deadline moved to another case (#519)

Decisions and reasons: [ADR 0101](../adr/0101-deadlines-of-a-moved-publication.md).

- The deadline does not change. Its page and the list say "A publicação deste prazo foi movida para outro processo",
  and the responsible person gets one notice for each move, unless they made it.
- The page offers to correct or cancel the deadline, and to make one on the new case from the publication (the link only
  for who may see that case).
- The warning ends when the deadline is cancelled, filed or met, when the publication comes back, or when someone with
  `law.cases.manage` and access to the case says "Conferi: o prazo fica neste processo"
  (`POST …/{id}/publicacao-movida/conferencia`, in the audit log with who and when).
- **Client portal:** an unconfirmed deadline is not shown to the client of its case, also when filed or met, and cannot
  be released. Confirming brings back what was released before.

