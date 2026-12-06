# Record of processing activities (ROPA, LGPD Art. 37)

- **Issue:** #105, from the #81 round-2 legal review (H7, J6 for the bases; F5 for the periods).
- **Periods and erasure:** [retention.md](retention.md); architecture: [ADR 0019](../adr/0019-retention-and-erasure.md).

Lei 13.709/2018 (LGPD), https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2018/lei/l13709.htm (checked
2026-12-03), **Art. 37:** "O controlador e o operador devem manter registro das operações de tratamento de dados
pessoais que realizarem, especialmente quando baseado no legítimo interesse."

The law firm (the tenant, `Firm`) is the **controller** of its clients' and cases' data; ActaZ is its **processor**.
Every table below is tenant-owned (`firm_id`), so one firm's records are never processed for another.

## Legal bases used

- **Art. 7º I** (consent of the data subject) covers optional newsletter subscriptions.
- **Art. 11 I** (specific, prominent consent) covers sensitive data supplied during initial triage.
- **Art. 7º V** (contract): "quando necessário para a execução de contrato ou de procedimentos preliminares relacionados
  a contrato do qual seja parte o titular, a pedido do titular dos dados;".
- **Art. 7º VI** (regular exercise of rights): "para o exercício regular de direitos em processo judicial,
  administrativo ou arbitral, esse último nos termos da Lei nº 9.307, de 23 de setembro de 1996 (Lei de Arbitragem);".
- **Art. 11 II d** (sensitive data, e.g. health or family matters in a case): "exercício regular de direitos,
  inclusive em contrato e em processo judicial, administrativo e arbitral, este último nos termos da Lei nº 9.307, de
  23 de setembro de 1996 (Lei de Arbitragem);".

## Processing activities

| # | Activity | Data subjects and data | Where | Basis | Period |
| --- | --- | --- | --- | --- | --- |
| 1 | Requested service intake (website and staff) | Prospects: name, e-mail, phone, intake text, website privacy acknowledgment; funnel opportunities (generic title, practice area, stage, structured loss reason); internal follow-up reminders (dates and status only) | `contacts`, `opportunities`, `follow_ups` | Art. 7º V | See [CRM legal decisions](crm-legal-rules.md), rule 4 |
| 1a | Optional sensitive information in triage | Prospects: sensitive content supplied for the request, consent evidence | Encrypted intake text in `contacts`; grant and revocation events in `contact_consents` | Art. 11 I | Revocation removes the intake text and preserves the authorization evidence |
| 1b | Newsletter opt-in | Subscribers: e-mail and consent evidence | `contacts`, `contact_consents` | Art. 7º I | Revocation ends permission to send and preserves the authorization evidence |
| 2 | Clients and the engagement (CRM) | Clients: identification and contact data | `contacts` | Art. 7º V | Not set by #81. TODO(legal) |
| 3 | Case dossiers | Clients, opposing parties, third parties: names, CNJ number, subject, description; sensitive data in family, health or criminal matters | `legal_cases` (encrypted when sealed) | Art. 7º VI; Art. 11 II d | Kept; erasure requests refused during the period ([retention.md](retention.md) §5) |
| 4 | Court publications linked to a case (DJEN, #27) | Parties and lawyers named in the court's text | `publications`, `publication_revisions` | Art. 7º VI | Text: 5 years after the case's final archiving |
| 4a | Court publications matched by a member's OAB, not yet linked to a case (`unmatched`, kept for triage) | Same | `publications` | Art. 7º VI | Once linked, as row 4; never linked: kept (period open, see [retention.md](retention.md) §2) |
| 5 | Publications that match nothing | Same | Never stored | Art. 6º III (necessity) | 0 days |
| 6 | Manually entered STF texts (#92, #104; H7) | Same | `publications` with `source = stf_manual` | Art. 7º VI | 5 years after the case's final archiving |
| 7 | Deadlines, hearings, expert examinations, filing proofs (#24, #29, #30) | Members (assignees, reviewers); parties named in titles and proofs | `deadlines`, `filing_proofs`, `hearings`, `expert_examinations` | Art. 7º VI | Follows the case; not set by #81 |
| 8 | Court portal credentials (#28; J6) | Members: their personal court logins | `court_credentials` (encrypted), `holder_user_id` | Art. 7º VI | None: hard delete on revocation and when the holder leaves |
| 9 | Credential reveal log | Members: who revealed which credential, when | `activity_log` (`court_credential.revealed`) | Art. 7º VI (accountability of access to the firm's court logins) | 5 years after each reveal |
| 10 | Sealed-case view log (#99) | Members: who opened a sealed case's pages, when | `sealed_case_views` | Art. 7º VI (CPC Art. 189 §1º: access restricted to the parties' counsel) | 5 years after the view or after the case's final archiving, whichever is later |
| 11 | Firm members (users, profiles, OAB registrations, lifecycle & access reviews) | Lawyers and staff: name, e-mail, OAB number, invite token hash, last access timestamp, suspension reason, access review confirmations | `users`, `firm_user`, `member_oab_registrations`, `access_reviews`, `sod_overrides` | Art. 7º V (the member's work for the firm) and Art. 7º VI (accountability & access audit); OAB numbers also Art. 7º VI (publication matching) | Removal is a soft delete with pseudonymization ([retention.md](retention.md) §4); invite tokens expire in 7 days and hashes are cleared on acceptance/cancellation ([ADR 0062](../adr/0062-user-lifecycle-revocation-sod.md)) |
| 12 | Activity log (audit) | Members: actions, ids; e-mail on login | `activity_log` | Art. 7º VI | Rows kept; a removed member's e-mail is pseudonymized |
| 13 | Domicílio Judicial Eletrônico for client companies (#82; J1–J6) | Client companies: CNPJ, razão social, API credentials; members registered as representatives: CPF; parties' process numbers in communication metadata (no content, links or party data from the listing) | `domicilio_clients`, `domicilio_credentials` (encrypted), `domicilio_representatives` (CPF encrypted), `domicilio_communications` (process number and opened links encrypted), `domicilio_openings` (append-only; CPF encrypted) | Art. 7º V (the client contract and its authorization term) and VI | Communications and openings: 5 years after the case's final archiving, or after the contract's end when there is no case; credentials: hard delete on revocation or contract end; admin log: 5 years ([domicilio.md](domicilio.md) §9) |
| 14 | Client Portal (#62, ADR 0058) | Clients (CRM contacts): portal access status, hashed login tokens/OTP codes, encrypted session IP/user-agent, append-only portal audit log, curated case/movement/deadline summaries, and document request uploads in Vault | `portal_accesses`, `portal_login_tokens` (hashes only), `portal_sessions` (token hash + encrypted IP/UA), `portal_audit_logs` (append-only; encrypted IP/UA), `vault_documents` | Art. 7º V and VI | Login tokens and sessions: short-lived (15m / 8h) and swept daily 24h after expiry/revocation; audit log: 5 years; client uploads: follow Vault retention; contact erasure revokes sessions, deletes tokens/access, and scrubs/deletes audit IP/UA |
| 15 | WhatsApp AI Assistant & Staff Inbox (#61, ADR 0060) | Prospects and clients: phone number, profile name, inbound/outbound message bodies, webhook payloads, privacy notice acknowledgment, opt-in/opt-out timestamps | `whatsapp_connections` (firm credentials encrypted), `whatsapp_webhook_events` (encrypted payload), `whatsapp_threads` (encrypted phone/name/intake state), `whatsapp_messages` (encrypted body) | Art. 7º V (preliminary procedures / engagement) and Art. 7º I (explicit template opt-in) | Processed webhook events: 30 days (`SweepWhatsapp`); messages and inactive threads: 24 months (`SweepWhatsapp`); contact erasure scrubs/deletes via `whatsapp::retention::scrub_for_contact` |
| 16 | Multichannel Capture Inbox (#64, ADR 0061) | Prospects and clients: channel attribution, entry point, matched contact/interaction references, duplicate candidate IDs (no message text) | `channel_capture_entries`, `channel_capture_hourly_caps` | Art. 7º V | Follows contact/interaction retention; contact erasure deletes `channel_capture_entries` via `channel_capture::scrub_for_contact` |
| 17 | LGPD Data-Subject Requests (#76, ADR 0063) | Prospects and clients: request type, channel, 15-day due date, encrypted verification method, decision reason, and response text; Vault export ZIP (7-day TTL) | `data_subject_requests`, `data_subject_request_events` (append-only), `vault_documents` | Art. 18 & Art. 16 I (legal obligation to demonstrate compliance) | Register and responses kept 5 years, then pseudonymized; export ZIP expires in 7 days |
| 18 | Confidentiality access logs, break-glass & security incidents (#74, ADR 0064) | Members: access timestamps on confidential cases/documents, encrypted break-glass justifications, 2FA TOTP secrets/recovery hashes, login attempt hashes, bulk export counts, incident containment notes, DPO contact & RIPD | `confidential_access_logs` (append-only), `break_glass_requests`, `user_two_factor`, `login_attempts`, `export_logs`, `security_incidents`, `security_incident_events` (append-only), `lgpd_governance_records` | Art. 46, Art. 48 & Art. 16 I LGPD; Art. 34 EOAB | Confidential access logs: 5 years after access or case archiving; 2FA secrets deleted on member removal when no active firm remains |
| 19 | GED document lifecycle, versioning & disposal (#65, ADR 0065) | Clients & members: immutable document versions (plaintext SHA-256, size, MIME, encrypted change notes), Decree 10.278/2020 digitization metadata (format, date, encrypted responsible person & process note), lifecycle transition logs, legal hold reasons, and disposal terms (IDs & hashes only) | `vault_documents`, `vault_document_versions` (append-only), `vault_document_lifecycle_logs` (append-only), `vault_retention_policies`, `vault_disposal_requests`, `vault_disposal_terms` (append-only) | Art. 7º V & VI LGPD; Law 12.682/2012; Decree 10.278/2020; Art. 16 I LGPD | Versions and digitization metadata erased with the document (case 5-year rule or category retention policy + two-person disposal); lifecycle logs and disposal terms (no content) kept for audit; member removal pseudonymizes actor IDs in lifecycle logs |
| 20 | Document templates, clause library & draft generation (#66, ADR 0066) | Clients (contact merge fields, encrypted per draft) and members (authors of clauses, templates and drafts): template and clause version history (texts, change notes, author ids), publication log, generation records (template and clause version ids, case and contact ids, Vault document id) and resolved merge-field values (encrypted) | `document_clauses`, `document_clause_versions` (append-only), `document_templates`, `document_template_versions` (append-only), `document_template_publications` (append-only), `document_generations` (`values_encrypted`), `vault_documents` (draft) | Art. 7º VI LGPD (firm's contract and case work); Art. 16 I (demonstrating compliance) | Drafts follow Vault retention (ADR 0065); generation values scrubbed on contact erasure (the record and draft stay); LGPD export includes draft metadata only (no values, no sealed or sigiloso case drafts); member removal does not pseudonymize template authors yet (follow-up) |

## Rights requests

- **Erasure of case data** (rows 3, 4, 6, 7): refused while the retention period runs, with the refusal and its reason
  logged (`lgpd.erasure_refused`); fulfilled once it has ended ([retention.md](retention.md) §5).
- **Members** (rows 8–12): removal from the firm pseudonymizes them in the logs and deletes their personal court logins.
- **Data-subject rights workflow** (Art. 18 LGPD, #76, [ADR 0063](../adr/0063-lgpd-data-subject-requests.md)): staff register (`/adm/lgpd`, `lgpd.gerir`) and Client Portal intake (`/portal/meus-dados`), identity verification, background ZIP export (excluding sealed cases, credentials, other clients, and privileged notes), retention-aware deletion/partial anonymization with SoD, correction tasks, and cross-channel consent revocation.

## TODO(legal)

1. Periods for rows 1, 2, 7 and 12 are not set by #81; ADR 0019 keeps them.
2. Row 9 and 10 bases: #81 names Art. 7º VI for the firm's case work; the review should confirm it also covers the
   access logs kept to show who saw sealed data and credentials.
