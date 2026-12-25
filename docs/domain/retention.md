# Retention, pseudonymization and erasure (LGPD)

- **Issue:** #105, from the #81 round-2 legal review (F5, F6, I11, H7, J6). Decisions are Gemini's answers in #81,
  implemented as given (owner rule).
- **Architecture:** [ADR 0019](../adr/0019-retention-and-erasure.md). Processing activities and their bases:
  [ropa.md](ropa.md).
- **Code:** `src/services/retention/` (periods, purge, erasure decision), `src/services/member_removal.rs`,
  `src/jobs/apply_retention.rs`, `src/http/handlers/adm/users/members.rs` (`destroy`),
  `src/http/handlers/law/{erasure_requests, secrecy_liftings, case_releases}.rs`, migrations
  `2026_12_04_000200` and `2026_12_04_000201`.
- **Tests:** `tests/retention/` (each period, idempotency, the trigger), `tests/erasure/` (member removal,
  erasure requests, lifting the secrecy).

## 1. Legal basis

Lei 13.709/2018 (LGPD), https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2018/lei/l13709.htm (checked 2026-12-03):

- **Art. 7º VI:** processing is allowed "para o exercício regular de direitos em processo judicial, administrativo ou
  arbitral, esse último nos termos da Lei nº 9.307, de 23 de setembro de 1996 (Lei de Arbitragem);".
- **Art. 11 II d** (sensitive data, without consent, when indispensable for): "exercício regular de direitos,
  inclusive em contrato e em processo judicial, administrativo e arbitral, este último nos termos da Lei nº 9.307, de
  23 de setembro de 1996 (Lei de Arbitragem);".
- **Art. 13 §4º:** "a pseudonimização é o tratamento por meio do qual um dado perde a possibilidade de associação,
  direta ou indireta, a um indivíduo, senão pelo uso de informação adicional mantida separadamente pelo controlador em
  ambiente controlado e seguro."
- **Art. 15 I:** processing ends on "verificação de que a finalidade foi alcançada ou de que os dados deixaram de ser
  necessários ou pertinentes ao alcance da finalidade específica almejada;".
- **Art. 16:** "Os dados pessoais serão eliminados após o término de seu tratamento, no âmbito e nos limites técnicos
  das atividades, autorizada a conservação para as seguintes finalidades: I - cumprimento de obrigação legal ou
  regulatória pelo controlador; […]".
- **Art. 18:** the data subject may obtain "IV - anonimização, bloqueio ou eliminação de dados desnecessários,
  excessivos ou tratados em desconformidade com o disposto nesta Lei;" and "VI - eliminação dos dados pessoais tratados
  com o consentimento do titular, exceto nas hipóteses previstas no art. 16 desta Lei;".

## 2. Periods (#81 F5)

"Final archiving" is a case with `status` `closed` or `archived` **and** a `closed_on` date. Since #519 ActaZ
fills in `closed_on` when a case ends, and lists the older cases without it (`cases.md`). A case without `closed_on`,
or reopened (`active`, `suspended`) while keeping an old `closed_on`, is never purged.

"Five years" is civil-calendar arithmetic (no court calendar, no business days; this is not a procedural deadline,
so the deadline engine is not involved). A period anchored on 29/02 ends on 01/03 when the destination year has no 29/02 (Civil Code art. 132 §3º). Data is kept through the last day of
the period and purged from the next day on. Dates are America/Sao_Paulo; timestamps are compared by their São Paulo
date.

| Data | Period | How |
| --- | --- | --- |
| Publication text linked to a case | 5 years after the case's final archiving | Daily job: `raw_text`, `raw_payload`, `sealed_content` and `source_url` are cleared, revisions are deleted, `content_purged_at` is set. The row stays (dates, tribunal, hash, case link), so deadlines and publication reviews keep their link. The publication page then shows "Texto eliminado: prazo de retenção de 5 anos após o arquivamento definitivo do processo (LGPD)." |
| Reasons for changing a deadline (#519) | 5 years after the case's final archiving | Daily job: `deadline_changes.reason_encrypted` is cleared. The dates and who changed them stay. |
| Manually entered STF texts (`source = stf_manual`, #92/#104, #81 H7) | 5 years after the case's final archiving | The same rule: it applies to every source. |
| Publications that match nothing | 0 days | The import never stores them (#27). |
| Court credentials | none | Hard delete on revocation (`DELETE /erp/juridico/cofre/{id}`) and when the holder (`holder_user_id`) is removed from the firm. |
| Credential reveal log (`activity_log`, `court_credential.revealed`) | 5 years after each reveal | Daily job deletes those rows only. |
| Sealed-case view log (`sealed_case_views`) | 5 years after the view or after the case's final archiving, whichever is later | Daily job; a view of an open case is kept; a view of a deleted case waits only for its own date. |
| Domicílio communications and their opening log, linked to a case (#82, J6) | 5 years after the case's final archiving | Daily job deletes the communication (metadata, encrypted process number and links) and its `domicilio_openings` rows. See [domicilio.md](domicilio.md). |
| Domicílio communications with no case (#82, J6) | 5 years after the client contract ended (`domicilio_clients.contract_ended_on`) | Daily job, the same way. |
| Domicílio API credentials (#82, J6) | none | Hard delete on revocation and when the contract end date is recorded; monitoring stops. |
| Domicílio administrative log (`activity_log`, `domicilio.admin.*`) | 5 years after each operation | Daily job deletes those rows only. |
| Case-linked Vault documents and filing proofs (#59, ADR 0047) | 5 years after the case's final archiving | The daily job and accepted case-erasure request finish pending legacy-source cleanup, then destroy wrapped keys and Vault metadata and mark linked filing proofs erased in the same transaction. Proof readers return `410 Documento eliminado`; migration and key rotation skip tombstones. The object is unlinked, then deleted; the daily orphan sweep retries a storage deletion that failed. A proof with pending migration cleanup remains linked for the next run. |
| Electronic-signature signer names and e-mails (#67, ADR 0068) | 5 years after the request reached a terminal state (`signed`, `refused`, `cancelled`, `failed`) | Daily job `ApplyRetention`: `signature_signers.name_encrypted` and `email_encrypted` become `[removido]`, `contact_id` is cut and `pii_scrubbed_at` is set, once `signature_requests.closed_at` (set by a trigger on the transition) is older than the cutoff. Signers are linked to the firm's contact with the same e-mail at creation, so contact erasure, merge and LGPD export find them. Status, hashes and the event trail stay. |
| Client Portal tokens, sessions, and audit logs (#62, ADR 0058) | Tokens/sessions: 24h after expiry/revocation; audit log: 5 years | Daily job `SweepPortal` (`portal.sweep`) deletes expired/consumed `portal_login_tokens` and expired/revoked `portal_sessions` older than 24 hours, and purges `portal_audit_logs` older than 5 years under `actaz.erasure = 'on'`. |
| What the firm released in the Client Portal (`portal_document_releases`, `portal_invoice_releases`, #519, ADR 0058): encrypted name for the client, who released it, first download | Until taken back, or the case, document or invoice is gone | Deleted with the parent row, and at once by sealing, another client of the case, revocation, merge, contact erasure and the anonymization of a former client. The partial anonymization of an LGPD request ([ADR 0063](../adr/0063-lgpd-data-subject-requests.md)) keeps the access and the releases on purpose, because that person can still be a client. The portal audit log keeps the acts, without names. |
| WhatsApp webhook events, messages, and threads (#61, ADR 0060) | Processed webhook events: 30 days; messages and inactive threads: 24 months (documented default) | Daily job `SweepWhatsapp` (`whatsapp.sweep`) deletes processed `whatsapp_webhook_events` older than 30 days, `whatsapp_messages` older than 24 months, inactive `whatsapp_threads` older than 24 months with no remaining messages, and `whatsapp_hourly_turn_caps` buckets older than 24 hours. |
| LGPD data-subject request register and export packages (#76, ADR 0063) | Export ZIP: 7 days; request register & responses: 5 years | Daily job `ApplyRetention` (`lgpd_requests::purge_expired`) expires and erases Vault export ZIPs past 7 days, and after 5 years pseudonymizes `data_subject_requests` (`contact_id = NULL`, clears encrypted verification/reason/response fields, sets `pseudonymized_at`) and clears `summary_encrypted` on `data_subject_request_events`. |
| Web sessions (`sessions`, #472): encrypted content, IP address and browser name of members, website visitors and portal clients | `SESSION_LIFETIME` after the last request (120 minutes); the row is gone at most one day later | A logout, a removal or a suspension deletes the row at once. Expired rows: 2 of 100 requests delete them all, and daily job `ApplyRetention` (`security_hardening::sweep_expired_sessions`) does it on days without requests. Basis: members, Art. 7º V; visitors and portal clients, Art. 7º IX. |
| IP address and browser name of a website submission with an optional authorization (`contact_consents`, #510), Art. 7º IX | 6 months after the submission | Daily job `ApplyRetention`: both columns become `NULL`, in batches of 500, for every firm. The consent evidence (purpose, status, text version and hash, date, channel) does not change. See the exception below. |
| Portal sessions (`portal_sessions`): encrypted IP address and browser name of clients, Art. 7º V and VI | 24h after expiry (8h) or revocation | Daily job `SweepPortal`; contact erasure clears the two values at once. |
| Portal audit log (`portal_audit_logs`): encrypted IP address and browser name of clients, and of members who act on a client's access, Art. 7º V and VI | 5 years after each entry | Daily job `SweepPortal`; contact erasure deletes the rows or clears the two values. |
| Request limits: IP address in the key of a cache counter, Art. 7º IX | The window of the limit, one hour at most, or a little longer | The cache expires the key. The store is set by `CACHE_STORE` (the database in production, as [deploy.md](../deploy.md) says; memory or Redis elsewhere): in the `cache` table an expired row stays until the next prune, which runs hourly while the cache is in use. |
| Hourly counters of the capture channels (`channel_capture_hourly_caps`): SHA-256 of firm and IP address, Art. 7º IX | **No end date** (open, §6) | Nothing deletes them. |
| Failed logins (`login_attempts`): SHA-256 of e-mail and IP address, and of the e-mail alone, Art. 46 | 24 to 48 hours after the last failure: the job runs once a day (a lock lasts 15 minutes) | A successful login deletes the pair's row, and a password reset deletes all rows of the account. Daily job `ApplyRetention` (`security_hardening::sweep_login_attempts`) deletes the rest. |
| Password reset links ([ADR 0062](../adr/0062-user-lifecycle-revocation-sod.md), #519): user id and a keyed hash of the token, Art. 7º V and Art. 46 | 60 minutes, or until used, replaced or ended (new password, sign-out from every device, end of the access) | The cache set by `CACHE_STORE` expires the key; in the `cache` table, until the hourly prune that follows. A removal changes the e-mail, so the link stops working at once. |
| E-mails with a reset link (`mail_outbox`, category `password_reset`): encrypted address, name and link | 24 to 48 hours after the request, sent or not: the job runs once a day | Daily job `ApplyRetention` (`password_recovery::sweep_expired`). |
| Firm member invitations (`firm_user.invite_token_hash`) | 7 days (expiry) or until accepted/cancelled | SHA-256 hash cleared on acceptance or cancellation ([ADR 0062](../adr/0062-user-lifecycle-revocation-sod.md)). |
| Access reviews (`access_reviews`) | Append-only audit record | Trigger blocks `UPDATE`/`DELETE`/`TRUNCATE` ([ADR 0062](../adr/0062-user-lifecycle-revocation-sod.md)). |
| Confidential access logs (`confidential_access_logs`, #74, ADR 0064) | 5 years after access or after the linked case's final archiving, whichever is later | Daily job `ApplyRetention` deletes expired rows under `actaz.erasure = 'on'`; member removal pseudonymizes `user_id` -> `NULL` and sets `user_pseudonym`. |
| User 2FA secrets (`user_two_factor`, #74, ADR 0064) | Deleted on member removal when no active firm membership remains | `services::member_removal::remove` hard-deletes `user_two_factor` when `!still_active`. A reset by an administrator or `user:reset-2fa` deletes the row too (#519). |
| GED document categories (`vault_retention_policies`, #65, ADR 0065) | Per-category firm policy (`petition`, `evidence`, `power_of_attorney`, `contract`, `receipt`: 5-year legal floor; `other`: 1-year floor / 5-year default; case-linked documents keep the 5-year case-closure rule from ADR 0019). *Floors & defaults to be validated by a lawyer before launch.* | Computed at archiving or case closure (`retention_ends_on`); blocked by manual or case legal hold and open #76 LGPD erasure requests. Past due documents enter the `/adm/eliminacao-documentos` queue for two-person disposal (`documentos.descartar`), writing an immutable `vault_disposal_terms` record (IDs & SHA-256 hashes only) and erasing Vault objects, wrapped keys, and all `vault_document_versions` while keeping `vault_document_lifecycle_logs` and the disposal term. |
| ActaZ commercial marketing inquiries (`marketing_inquiries`, #210) | Platform-level controller (ActaZ, not tenant-owned); `TODO(legal)` retention window & Art. 18 VI erasure command follow-up before launch | Contact fields (`name_encrypted`, `email_encrypted`, `phone_encrypted`, `message_encrypted`) encrypted at rest with `APP_KEY` and rotated via `sealed:rotate-keys`; explicit consent text version (`marketing-demo-2026-12`) and timestamp recorded. |
| Publication watchlist hits (`publication_watchlist_hits`, #217) | Unlinked/pending/dismissed/expired hits: 30 days (`expires_at`); linked hits: follow case/contact retention | Daily job `ApplyRetention` calls `watchlist::purge_expired_hits` to delete expired hits where `status IN ('pending_review', 'dismissed', 'expired')`. Contact erasure deletes the contact's watchlists and hits; contact merge re-points and deduplicates them; member removal clears `created_by_user_id` and `reviewed_by_user_id`. |
| Firm e-CNPJ A1 custody & NFS-e issuance (`firm_certificates`, `firm_certificate_usage_logs`, `firm_nfse_settings`, `nfse_documents`, #439, ADR 0086) | Certificate secrets: hard-purged on revocation; usage logs & NFS-e documents: 5 years (fiscal retention, CTN Art. 173/174, aligned with `invoices`) | Revocation immediately wipes `wrapped_dek`, `pfx_ciphertext`, and `pin_ciphertext` under `actaz.erasure = 'on'`. `nfse_documents` encrypts `taker_document_encrypted`, XML payloads, and reason fields with `APP_KEY` (all rotated by `sealed:rotate-keys`); once a contact passes fiscal retention, `scrub_contact_on_erasure` clears `taker_document_encrypted`, XML payloads, `cancellation_reason_encrypted` (reason of a cancellation or of an administrator's closing), `rejection_message`, and `rejection_guidance`. The production XML mirror stored in `invoices.nsfe_xml_encrypted` follows the exact ADR 0039 / ADR 0044 rule already used for manually recorded notes: retained for 5 years under CTN Art. 173/174 and LGPD Art. 16 I (protected by `guard_invoice()`), rotated by `sealed:rotate-keys`, and never modified by contact erasure during the fiscal retention window. The client's address, personal-use answer, public-body level, and the answers about a company of the Union and the CSLL agreement (`finance_contact_documents.address_encrypted`, `personal_use`, `public_body_level`, `federal_state_company`, `csll_agreement`) are deleted with the client's CPF/CNPJ row on erasure and exported with the contact. `nfse_documents` metadata and the written reason of a cancellation or closing are exported in LGPD Art. 18 contact exports, and member removal pseudonymizes `firm_certificate_usage_logs` and clears actor FKs on `firm_certificates`, `firm_nfse_settings` (also `ibscbs_reduction_confirmed_by`), `nfse_documents`, and `firms.nfse_cert_opted_in_by`. |

Not covered by #81 F5, so kept for now: the rest of the activity log, case dossiers, deadlines, hearings, contacts.

**Exception to the 6 months of `contact_consents` (#510).** A record that belongs to a security incident or an illegal
act under investigation, or that is evidence for a contract, may stay longer on another basis (Art. 7º VI, or Art. 16
I). ActaZ has no hold that covers a consent record: the legal hold (ADR 0065) is for Vault documents, and the incident
register (ADR 0064) has no link to a contact. **The daily job does not skip such a row.** Before the six months end,
the firm must keep the two values somewhere else, for example in the containment notes of the incident. No screen
shows them and they are encrypted with the application key (`APP_KEY`), so ActaZ, which runs the application, has to
decrypt them at the firm's request.

**Publications stored as `unmatched`** (an active member's OAB pair matched, but no firm case has the CNJ number) are
stored for triage. They are not "publications that match nothing": an intimation to one of the firm's own lawyers has
a confirmed link to the firm, which is what F1 allows storing, and it is how the firm learns of a case it has not
registered yet. Once a lawyer links one to a case, that case's 5-year clock applies. A publication that is never linked
has no case to anchor the clock and is kept. `TODO(legal)`: a period for never-linked publications is not set by #81
F5; it goes to the next AI review round.

Obligation records for documents and contracts ([ADR 0067](../adr/0067-expiration-and-obligation-alerts.md), #68) follow their links:

| Data | Period | How |
| --- | --- | --- |
| Obligations linked to a case (`document_obligations`, with history and alert claims) | Until the case is finally archived and its 5-year period ends | The retention job deletes them with the case; history and alert claims cascade. |
| Obligations of a contact | Until the contact is erased | Erasure replaces the title and notes with `[removido]`, cuts the contact link and clears the history reasons. |
| Obligations of an erased Vault document | Until the document is erased | Erasure replaces the title and notes with `[removido]` and cuts the document link; the date and status remain. |

Electronic signature records ([ADR 0068](../adr/0068-electronic-signatures.md), #67) follow the document: the signed version is a Vault version (ADR 0065); the request keeps its status and digest after the document is erased; signer names and e-mails are scrubbed when their contact is erased. The provider keeps its own copy, which ActaZ cannot delete yet. Signer PII is also scrubbed 5 years after the request closes (see the table in section 2). Automatic purges (the 5-year case job) skip Vault documents under a legal hold or with `retention_ends_on` in the future, and also scrub the template-generation values (`document_generations.values_encrypted`) of the erased documents.
| Obligations of a removed member | Until the firm's own retention or erasure | The administrator chose who takes over the open ones when the member was removed (or nobody), and history actors become pseudonyms. |
| In-app notifications of obligations (`in_app_notifications`) | As for in-app notifications | They carry only the kind, date and days left, never the title, notes or document content. |

## 3. The retention job

`ApplyRetention` (`retention.apply`), daily at 08:00 UTC (05:00 in São Paulo), `on_one_runner`, without overlapping.
It calls `services::retention::purge(today)`, whose case and log periods run in **one transaction** with
`set_config('actaz.erasure', 'on', true)` (transaction-local). The IP addresses and browser names of `contact_consents`
follow in batches, each in its own transaction with the same setting. The job logs its counts through `tracing` (`publications_scrubbed`, `revisions_deleted`,
`reveal_logs_deleted`, `views_deleted`, the Domicílio's `domicilio_communications_deleted`,
`domicilio_openings_deleted`, `domicilio_admin_logs_deleted`, `vault_documents_erased`, `signers_scrubbed`,
`watchlist_hits_purged`, and `consent_origins_erased`). Never content, sealed or
not, and nothing in the activity log. It is
idempotent: a second run on the same day purges nothing.

## 4. Removing a member (soft delete and pseudonymization, F5 item 7, I11)

ADM > Usuários & Perfis, "Remover" (`DELETE /adm/users/{member_id}`, `adm.users.manage`). The page asks for a
confirmation. Another firm's member is a 404; nobody removes themselves, and the firm's last holder of
`adm.users.manage` can't be removed (the page shows a pt-BR error and nothing changes).

The dialog shows how much open work the person has (`GET /adm/users/{member_id}/trabalho`) and asks who takes over each
kind. Everything except a deadline may stay "Sem responsável" (#519, ADR 0019). Closed work keeps the person it had,
also won and lost opportunities (ADR 0023): pages and reports show "Usuário removido (…)" there.
Work in cases that the administrator may not see is not counted; it goes to somebody who may already see the case.

A member removed before the hand-over existed may still hold open work. The row of this person then says so, and
"Transferir trabalho" asks the same questions (`POST /adm/users/{member_id}/trabalho`, logged as
`firm_user.work_handed_over`). Nothing is given to anybody by a migration, because the software can't know who takes it.

First the open work changes hands (`services::member_handover`). Then, in the same
transaction (`services::member_removal::remove`), with a fresh pseudonym `usuario_removido_<uuid>`:

1. The membership: `active = false`, `removed_at` set (a soft delete; the row stays and the page shows "Removido").
2. The court credentials they hold (`holder_user_id`) are hard-deleted.
3. They leave every allow-list of the firm (`case_members`).
4. Their OAB registrations are deactivated, so the publication import stops searching them. Their Domicílio
   representative rows (with the CPF) are deleted (#82); the Domicílio opening log keeps their id and encrypted CPF for
   its period, as the evidence of who took ciência.
5. The sealed-case view log: `user_id` → `NULL`, `user_pseudonym` → the pseudonym, on all their rows of this firm.
   The Domicílio opening log (#82) gets the same treatment: `user_id` and the encrypted `cpf` → `NULL`,
   `user_pseudonym` → the pseudonym, so the record of the ciência stays for its retention period without the CPF.
6. The activity log keeps every row and its `user_id`; new `auth.login` entries log `user_id` only, and any legacy
   `email` key in metadata is stripped on removal.
7. If they have no active membership left in any firm, the `users` row is pseudonymized: name = "Usuário removido (3f2a)"
   (the first characters of the pseudonym's uuid), e-mail = `<pseudonym>@removido.invalid`, password scrambled, remember token and sessions removed, `deleted_at` set. Every
   log and workflow record (deadline assignments and double checks, filing proofs, publication and deadline reviews,
   hearings, calendar entries…) refers to the person by id only, so all of them now show that name. If the person
   still works for another firm, the row is left alone (that firm still needs it) and only this firm's view log and
   metadata are pseudonymized.

A scheduled report about the work of the removed member is paused and keeps its filter: without it, the report would show
the work of the whole firm. Of an obligation, only the references to the removed member are cleared.

The removal is logged as `firm_user.removed` with counts only. The logs stay for their own periods.

## 5. Erasure requests on case data (F5 item 7)

Dossier panel "Sigilo e credenciais" → "Pedido de eliminação de dados (LGPD)", for holders of
`law.erasure_requests.manage` (seeded for Administrator) on a case they can see (`POST
/erp/juridico/cases/{id}/pedidos-eliminacao`, the date the request was received).

| Case | Answer | Logged |
| --- | --- | --- |
| Not finally archived | Refused: the 5-year period has not started | `lgpd.erasure_refused`, `reason = retention_not_started`, `retained_until = null` |
| Archived, period running | Refused until the period's last day | `lgpd.erasure_refused`, `reason = retention_period_running`, `retained_until` |
| Archived, period over | Accepted: the case's publication texts and expired views are purged now | `lgpd.erasure_fulfilled` with counts and `retention_ended_on` |

Every refusal's metadata carries `received_on` and `legal_basis` ("LGPD art. 7º VI e art. 11 II d; art. 16 I; art.
18 IV e VI"): the data is processed for the regular exercise of rights in judicial proceedings, not on consent, so
Art. 18 VI does not reach it, and it is not "desnecessário" or "excessivo" (Art. 18 IV) while the period runs. The log
never holds the requester's identity or case text.

## 6. TODO(legal)

1. Art. 16 I names "obrigação legal ou regulatória", while the basis during the period is Art. 7º VI. The refusal cites
   both, as #81 F5 does; the final review should confirm the wording of the refusal.
2. An erasure request after the period purges the data that has a period (publication texts, views). Whether the case
   dossier itself (title, parties, deadlines) must then be erased is not decided in #81; it is kept.
3. Periods for data not covered by #81 F5 (the rest of the activity log, dossiers, contacts and leads).
4. A period and a sweep for `channel_capture_hourly_caps`, which holds a hash of an IP address.

## CRM contacts and conflict records

The CRM sweep runs daily at 03:30 São Paulo time. It uses civil dates and acts on the due date or later. Civil Code art. 132 §3º uses the same day number or the following day when the destination month lacks that number.

| Record | Due date | Treatment |
| --- | --- | --- |
| Lead with only lost opportunities | Six months after the latest loss | Erase CRM personal data. |
| Lead with open opportunities | Six months after the later of contact creation and last interaction | Mark open opportunities lost with `sem_retorno`, then erase CRM personal data. |
| Client with no open opportunities and all linked cases closed or archived with closure dates | Five years after the latest linked case closure | Anonymize the contact in place and erase CRM personal data. |
| Lead erasure request | Immediately | An administrator or eligible lawyer can submit the request. A contact linked to Law or Domicílio is protected from deletion to preserve those records. |
| Minimal ex-lead conflict record | Five years after erasure | Purge the record. |
| Minimal ex-client conflict record | Indefinitely while the firm exists | Keep only for conflict screening when an opportunity has an opposing party or the client has a linked legal case. |

A contact is a client for retention if its type is `client` or it has a won opportunity. A client without a linked case or with a case outside the final statuses has no computable due date. Client erasure requests are refused under LGPD arts. 7º VI and 16 I. The five-year client rule uses [EOAB arts. 25 and 25-A](https://www.planalto.gov.br/ccivil_03/leis/l8906.htm) and [Civil Code art. 206 §5º II](https://www.planalto.gov.br/ccivil_03/leis/2002/l10406compilada.htm).

Erasure removes interactions, consent records, follow-ups, intake checklists, proposals, opposing parties and clearances, also those of the cases of the client (their conflict status goes back to “not checked”). The client contact ID survives with a generic name, cleared personal fields and an anonymization timestamp. CPF or CNPJ, address, tax answers and the contact person of a company go too (`finance_contact_documents`, `contacts.contact_person`, and the old `contacts.tax_document_encrypted`, which the erasure left behind until [ADR 0096](../adr/0096-client-registration-and-document.md)). Linked legal records and M1 retention remain governed by their own retention rules. Audit events retain IDs, the processing basis and a conflict-record flag.

When a lead disclosed an opposing party or had a proposal issued, CRM retains one conflict record with the encrypted subject and opposing-party names, encrypted document numbers and keyed indexes where available, normalized opposing-party name keys, triage date, erasure date and purge date. Administrators can open the record. Screening exposes the source and match type and withholds names. The record serves conflict screening under LGPD arts. 7º VI and 16 I and CED arts. 19–21. It carries no commercial contact details or follow-ups.

When an anonymized former client had an opposing party on an opportunity or any linked legal case, CRM keeps one `ex_cliente` conflict record with the encrypted client identity, encrypted opposing-party names and documents with keyed indexes where available, normalized opposing-party name keys, triage and anonymization dates, and engagement start/end years. Sealed cases qualify the client but their counterparties are not copied; the existing case-screening path preserves visibility and disclosure controls. It has no purge date and is used only for conflict screening while the firm exists. This follows the #81 M3 round Q24 decision under CED arts. 19–21 and 35–36 and LGPD arts. 7º II and 16 I. The daily purge applies only to `ex_lead` records.

The routine applies LGPD arts. 15 I and 16 I and IV at the end of processing and art. 18 VI for lead requests. Under LGPD arts. 12 and 16 IV, funnel reporting retains only aggregate counts grouped by firm, opportunity creation month, practice area, acquisition channel, outcome, structured loss reason and assignee membership.

Process monitoring ([ADR 0073](../adr/0073-public-process-monitoring.md), #70): `process_monitors` and `process_movements` follow the case. They are deleted with the case's other dependents when the case is finally archived (the retention job) and by a case-level erasure. Movement text and CNJ numbers are encrypted; notifications carry no title or text.
Tax estimates ([ADR 0072](../adr/0072-taxes.md), #72): `firm_tax_profiles` and the append-only `tax_period_confirmations` hold rates and aggregate amounts only, never client data, and follow the firm's fiscal-document retention (ADR 0044, five years). Member removal clears `updated_by_user_id` / `confirmed_by_user_id` and keeps a pseudonym on the snapshots; contact erasure and merge do not touch them. The closings of a month (`finance_month_closures`, [ADR 0100](../adr/0100-closing-a-month.md)) follow the same rule: the reason for reopening is encrypted, and a pseudonym replaces who closed or reopened.
Assisted court filing ([ADR 0079](../adr/0079-court-filing-automation.md), #212): `filing_packages`, `filing_package_attachments`, and `filing_attempts` follow their parent `legal_case` via `ON DELETE CASCADE` on case purge. Protocol receipts stored as `FilingProof` / Vault `receipt` documents follow ADR 0015/ADR 0047 case retention (five years after final archiving). Protocol numbers (`protocol_number_encrypted`, `secondary_protocol_encrypted`, on the package and on each attempt), court-check discard justifications (`court_check_reason_encrypted`, encrypted for every case), and sealed package/attachment metadata (`sealed_metadata_encrypted`, `sealed_label_encrypted`) are encrypted with `APP_KEY` and rotated by `sealed:rotate-keys`. Member removal nullifies user actor FKs (`created_by_user_id`, `confirmed_by_user_id`, `double_checked_by_user_id`, `filed_by_user_id`, `court_checked_by_user_id`, `actor_user_id`) while preserving the audit history. A number the database could not record waits in one encrypted file under `court-filing/unsaved-answers/` on the Vault's disk until the every-minute sweep records and deletes it; when the case was erased in the meantime, only a hash of the number stays in `activity_log` (#457).

Certificate custody vault & automated PJe filing ([ADR 0079](../adr/0079-court-filing-automation.md), #359): `filing_credentials` stores envelope-encrypted opt-in A1 `.pfx`/PIN (fresh 256-bit DEK per credential with AAD bound to `(firm_id, credential_id, user_id, purpose)`) and `APP_KEY`-encrypted Cloud A3 PSC references; both are rotated by `sealed:rotate-keys`. `filing_member_cpfs` holds the CPF an administrator recorded for a member (encrypted, rotated by the same command, #457); it is deleted when the member is removed. Revocation or member removal immediately purges `wrapped_dek`, `pfx_ciphertext`, `pin_ciphertext`, and `cloud_credential_ref_encrypted` inside `actaz.erasure = 'on'` and appends `revoked_purged` to `certificate_usage_logs`. `certificate_usage_logs` is append-only (DB trigger with `actaz.erasure = 'on'` exception), pseudonymized (`user_id = NULL`, `actor_pseudonym`) on member removal, and retained for five years after the linked case's final archiving or five years after the operation for non-case events (`TODO(legal)` #81). Evidence screenshots captured during automated filing are stored as encrypted Vault `evidence` documents (`retention_obligation = true`) following case sealing and retention.

Client plain-language case-act explanations ([ADR 0082](../adr/0082-client-case-act-explanations.md), #220): `case_act_explanations` follows its parent `legal_case` via `ON DELETE CASCADE` on case purge. All three encrypted columns (`structured_facts_json_encrypted`, `draft_text_encrypted`, `approved_text_encrypted`) are encrypted with `APP_KEY` and rotated by `sealed:rotate-keys`. If the parent case is sealed, rows are immediately hidden from the Client Portal (`portal_visible = false`) and revoked. Contact erasure or LGPD partial anonymization hides and scrubs/deletes the contact's explanation rows; contact merge re-points `contact_id`; LGPD portability export includes approved explanations on non-sealed, normal-confidentiality cases only; member removal nullifies `generated_by_user_id`, `approved_by_user_id`, and `rejected_by_user_id`.
