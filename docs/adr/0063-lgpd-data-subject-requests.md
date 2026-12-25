# ADR 0063: LGPD Data-Subject Requests (Export, Deletion, Correction, Revocation)

- **Status:** Accepted
- **Date:** 2026-12-06
- **Issue:** [#76](https://github.com/luisfelipeluis49/actaz/issues/76)
- **Related:** [ADR 0019](0019-retention-and-erasure.md) (Retention & erasure), [ADR 0021](0021-crm-intake-and-consent.md) (CRM intake & consent), [ADR 0030](0030-crm-retention-and-erasure.md) (CRM retention & erasure), [ADR 0047](0047-vault.md) (Vault), [ADR 0058](0058-client-portal.md) (Client portal), [ADR 0060](0060-whatsapp-ai-assistant.md) (WhatsApp AI assistant), [ADR 0061](0061-multichannel-capture-unification.md) (Multichannel capture)

## Context

ActaZ's tenant law firms (`Firm`) are LGPD controllers of their clients' and prospects' personal data; ActaZ is the operator/processor. Earlier milestones built consent tracking (`contact_consents`), CRM retention and erasure (`crm_retention`), member pseudonymization, Vault encrypted storage, Client Portal sessions, WhatsApp retention/export, and multichannel capture export/scrubbing. A unified workflow is needed to register, verify, fulfill, and audit data-subject rights requests under Art. 18 of Law 13.709/2018 (LGPD).

## Decision

### 1. Request Register & Types

A new firm-scoped table `data_subject_requests` (with an append-only `data_subject_request_events` audit history) tracks every request:
- **Types (Art. 18 LGPD):** `confirmacao`, `acesso`, `correcao`, `anonimizacao_bloqueio_eliminacao`, `portabilidade`, `eliminacao`, `informacao_compartilhamento`, `revogacao_consentimento`.
- **Channels:** `manual`, `website_form`, `website_chatbot`, `whatsapp`, `client_portal`.
- **Due dates (Art. 19, I and II LGPD):** Full declaration due date (`due_on`) is computed deterministically as `received_on + 15` calendar days. Simplified immediate replies (`art. 19, I`) are tracked separately via `simplified_replied_at`. *(Legal choice to be validated by a lawyer before launch: calendar days vs. business days for the 15-day Art. 19 II period.)*
- **Statuses:** `recebida`, `identidade_pendente`, `em_analise`, `atendida`, `negada_parcial`, `negada`, `cancelada`.
- **Permission & Concurrency:** Managed under `lgpd.gerir` (seeded for `Administrator` by default), with optimistic `expected_revision` (`409 Conflict` on stale tab).

### 2. Intake & Identity Verification

- **Staff intake (`/adm/lgpd`):** Starts in `identidade_pendente`. Staff must record the verification method (`identity_verification_method_encrypted`) before advancing, exporting, correcting, or deleting.
- **Client Portal (`/portal/meus-dados`):** Authenticated portal clients may submit `acesso`, `portabilidade`, `correcao`, `eliminacao`, and `revogacao_consentimento` requests for their own `contact_id` without free-text attachments. Because the portal session already proves identity, portal requests start in `recebida`.
- **Public website:** `/privacidade` links to the firm's `/contato` page (no unauthenticated public request form).

### 3. Export (`acesso` / `portabilidade`)

- `services::lgpd_requests::export` builds a firm-scoped package for a single `contact_id` from CRM (`contacts`, `contact_consents`, `contact_interactions`, `opportunities`, `proposals` metadata), WhatsApp (`whatsapp::retention::export_for_contact`), multichannel capture (`channel_capture::export_for_contact`), Client Portal (`portal_accesses`, `portal_audit_logs` actions), `document_requirements` (never those of sealed cases, #519), and non-sealed `legal_cases` (`is_sealed = FALSE`). Every column kept encrypted goes out decrypted; a test opens the ZIP and fails on any value that `APP_KEY` can still open. It also carries what is kept about the person beside those records: the CPF or CNPJ on their invoices and the answers kept with it for tax notes (`finance_contact_documents`), the bank details for money held for them (`client_fund_bank_details`), the dates and status of the reminders to contact them (`follow_ups`) and the list of their own rights requests (type, channel, date and status; no reasons or answers).
- **Exclusions:** Sealed-case content (`is_sealed = TRUE`), court credentials, other clients' data, internal privileged notes, raw AI validation/agent outputs, and lawyer work product are strictly excluded. Export content is **never** sent to an LLM or indexed in RAG.
- **Delivery:** Packaged as a ZIP (`dados-titular.json` + `resumo-titular.txt`) by `GenerateLgpdExport` using an atomic `UPDATE ... WHERE export_status IN ('pending', 'failed') ... RETURNING`, stored AES-256-GCM encrypted in the Vault (`application/zip`) with a 7-day expiry (`export_expires_at`), and delivered via short-lived authenticated download (`/adm/lgpd/{id}/exportar/download` or `/portal/meus-dados/{id}/download`). Every download is logged. *(TTL of 7 days to be validated by a lawyer before launch.)*

### 4. Deletion & Retention Exceptions (`eliminacao` / `anonimizacao_bloqueio_eliminacao`)

- A decision matrix (`deletion::preview_deletion_decision`) inspects CRM, Law, Domicílio, and Finance retention state and displays per-category treatment:

| Category | Clean lead | Open case / client / retention-bound |
| --- | --- | --- |
| CRM contact, opportunities, interactions | Delete (`crm_retention::request_erasure`) | Partial anonymization (Art. 7º V/VI, Art. 16 I) |
| Consents | Delete | Revoke marketing; retain proof (Art. 16 I) |
| WhatsApp & Portal | Delete threads/messages/tokens/sessions | Mirror opt-out, revoke sessions/tokens, keep audit |
| Multichannel capture | Delete (`channel_capture::scrub_for_contact`) | Delete (`channel_capture::scrub_for_contact`) |
| Legal cases & Domicílio | N/A | Retain (Art. 7º VI, Art. 16 I) |
| Finance & fiscal records | N/A | Retain until `finance_retention_until` (Art. 16 I) |

- **Two-person rule (SoD):** The staff member who registered the request (`created_by_user_id`) cannot execute the deletion decision (`403`).
- **Only one responsible person (#519):** when no other active member of the firm holds `lgpd.gerir`, the person who registered the request may decide it (`deletion::duties`). They must type why (at least 10 characters). The reason goes encrypted into the history of the request (`decided_alone`), and the activity log notes it without the text (`lgpd.request.decided_alone`), as for the invoice of a lawyer who works alone. The server checks at the moment of the decision, so a second member with the permission brings the rule of two back.
- Partial anonymization and refusals require a recorded legal reason (`decision_reason_encrypted`) and set `negada_parcial` or `negada`. Deletion is idempotent, firm-scoped, and logged without personal data.

### 5. Correction, Consent Revocation & Response

- **Correction (`correcao`):** Updates the contact, records an `activity_log` entry, and creates a `Task` (`correction_task_id`).
- **Consent revocation (`revogacao_consentimento`):** Revokes all active consents across `newsletter`, `service_sensitive_data` (clearing triage text unless proceedings ground exists), and `whatsapp_messaging` via `channel_capture::mirror_whatsapp_opt_out_tx`.
- **Ready answers for deletion (#519):** while a deletion request is open, the page offers one ready text per decision. Executing the erasure and keeping records under retention both end as the data allows (complete or partial), so both say that; a refusal has its own text. The text changes with the choice until a person types in the box, and what was typed is kept. A decision saves a response text only when the person typed one.
- **No answer before the deletion decision (#519):** while a deletion request has no decision, the server refuses to send an answer (error on `response_text`) and the request stays open. The answer used to close it as `atendida`: the person was told of an erasure nobody had executed, and the two-person rule was passed by. The page says that the decision is missing and shows no send button; who may decide can already write the answer, which is saved with the decision.
- **Interim answer (#519):** a deletion request that waits for its decision can still be answered (`interim_text`, `POST /adm/lgpd/{id}/resposta-provisoria`). The answer goes out the way the final one does (portal or manual), the history keeps every one of them, and the request stays open: status, due date and `response_sent_at` do not change, and the page says so. The ready text says that nothing was erased yet. In the portal it is shown until the final answer is there.
- **Decided is not answered (#519):** a deletion request that is decided but not answered stays at the top of the list as open (`Falta responder`) and can become overdue, because the person has heard nothing yet.
- **Response:** Staff edit a templated pt-BR response (`response_text_encrypted`) and send it to the portal inbox (`response_channel = 'portal'`) for portal requests or record it for manual delivery (`manual`). No automated decisions are made without staff.

### 6. Retention of the Request Register & Security

- `data_subject_requests` and `data_subject_request_events` are retained for **5 years** (`retention::purge` -> `lgpd_requests::purge_expired`), after which the request row is pseudonymized (`contact_id = NULL`, encrypted text fields cleared, `pseudonymized_at` set). *(5-year register retention to be validated by a lawyer before launch.)*
- All encrypted columns (`identity_verification_method_encrypted`, `decision_reason_encrypted`, `response_text_encrypted`, `interim_response_encrypted`, `summary_encrypted`) are covered by `sealed:rotate-keys` with transaction-local GUC save/restore.
- All ADM and Portal LGPD pages use `encrypt_history(true)` and `Cache-Control: private, no-store`.

### Amendment: confidential material is excluded from the export

The data-subject export excludes **confidential** (`confidencial`) and **sigiloso** cases and Vault documents, exactly like sealed cases (`is_sealed = TRUE`). Only `normal` cases and documents are exported. The same filter applies to `legal_cases`, `vault_documents`, `document_generations` and `document_obligations` (an obligation linked to a hidden case or document is omitted), and matches `process_monitoring::export_for_contact` ([ADR 0073](0073-public-process-monitoring.md)).

TODO(legal): confirm in the #81 round how the Art. 18 LGPD right of access interacts with professional secrecy (Art. 7º, II and XIX of Law 8.906/1994) for confidential material. Until answered, the safer reading (exclusion) is used.

The person is told (#519): the JSON (`restricted_records_notice`), the summary and the ready answer of an access or portability request always say that records under restricted access may exist, were left out, and that the firm answers about them. No count and no name goes to the person. The member who answers sees, on the request page, how many **confidential** records of each kind were left out (`export::restricted_counts`). Sealed cases, and everything that hangs from them, are in no count. Which confidential content may go out stays open (#512); document requirements of confidential cases are still included, and so are explanations of them that the client reads in the portal now (ADR 0082); that is part of the same question.
