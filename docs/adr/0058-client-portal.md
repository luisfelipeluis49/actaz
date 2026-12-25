# ADR 0058: Client Portal (Case Tracking, Deadlines, Document Requests)

- **Status:** Accepted
- **Date:** 2026-12-06
- **Issue:** [#62](https://github.com/luisfelipeluis49/actaz/issues/62); changed by [#519](https://github.com/luisfelipeluis49/actaz/issues/519) (release rule, invitation, own files, notices)
- **Related:** [ADR 0021](0021-crm-intake-and-consent.md) (CRM intake & consent), [ADR 0030](0030-crm-retention-and-erasure.md) (CRM retention & erasure), [ADR 0047](0047-vault.md) (Vault), [ADR 0054](0054-document-upload-validation.md) (Document upload validation)

## Context

Law firm clients need a dedicated portal at `/portal` to follow their non-sealed cases, view selected movements and deadlines, and respond to document requests without gaining access to the firm's internal ERP, other clients' records, other firms' data, or sealed cases (`segredo de justiça`, Art. 189 CPC).

## Decision

### 1. Separate Authentication Realm

Clients are CRM `contacts`, never `users` (firm members). The portal uses an isolated authentication realm:

- **Eligibility (`portal_accesses`):** Firm staff with `portal.gerir` (seeded for `Administrator` by default) invite a CRM contact (`status = 'convidado'`), recording `legal_basis` (`lgpd_7_v`) and optional privacy-notice version/acknowledgment. Staff can suspend (`suspenso`) or revoke (`revogado`) access at any time.
- **Invitation e-mail (#519):** inviting and re-inviting put an e-mail into the outbox (category `portal_invitation`) in the same transaction as the access. It carries the firm's name and the address of the login page, never a token: a link that signs somebody in would lie in a mailbox for days, while the login link lives 15 minutes. `portal_accesses.invitation_mail_id` points to that e-mail, so the contact page shows whether it is waiting, sent, failed or cancelled. Without an e-mail address, or on a server that writes its e-mails to the log, nobody is invited and staff read why. The invitation also says, without naming them, that documents are waiting when released cases have open requests: one e-mail, not two.
- **E-mails of one client (#519):** `mail_outbox.contact_id` says whose e-mail a portal mail is (login, invitation, document request). The same invitation, and the notice about requests, go to a contact at most once in 10 minutes. A second click on "Reenviar convite" is refused with a text; a corrected address gets its invitation at once; after a suspension the access comes back without a second e-mail. Suspending or revoking the access cancels what has not left yet. So does a change of the client's e-mail address ([ADR 0096](0096-client-registration-and-document.md)); staff then send the invitation to the new one. A login reads the state of the access again after it has the lock, so an access that is suspended or revoked while a login ends stays that way and no session starts. Erasing or anonymizing the contact deletes all of these rows, which hold the name and the address.
- **Passwordless login (`portal_login_tokens`):** Clients sign in via an email magic link **plus** a 6-digit one-time code (no passwords). Both the magic token and the OTP code are generated with a CSPRNG and stored **only as SHA-256 hashes** (`magic_token_hash`, `otp_code_hash`). Emails are stored as firm-scoped SHA-256 hashes (`email_hash`). Tokens are single-use (`consumed_at`), expire in 15 minutes (`expires_at`), and lock out after 5 failed OTP attempts (`attempt_count`).
- **Session isolation (`portal_sessions`):** Upon verification, the server generates a random session token, stores its SHA-256 hash in `portal_sessions`, and sets an encrypted `HttpOnly`, `SameSite=Lax`, `Path=/portal` cookie (`actaz_portal_session`) separate from the ERP session cookie. Sessions have a **30-minute idle timeout** (`last_activity_at`) and an **8-hour absolute maximum** (`expires_at`). A portal session can never authorize an ERP route, and an ERP `users` session can never authorize a portal route.
- **Logout & revocation:** Clients can log out of the current session (`POST /portal/sair`) or all sessions (`POST /portal/sair-de-todos`). Suspending, revoking, or erasing/anonymizing a contact immediately revokes all `portal_sessions` and deletes all `portal_login_tokens`.

### 2. Threat Model

| Threat | Mitigation |
| --- | --- |
| **Token / OTP theft** | 15-minute TTL, single-use (`consumed_at`), SHA-256 hash-only storage, constant-time comparison (`subtle::ConstantTimeEq`), 5-attempt OTP lockout. |
| **Email enumeration** | `POST /portal/entrar` always returns the exact same generic pt-BR message and HTTP status regardless of whether the email exists, has portal access, is suspended, or belongs to another firm. |
| **One e-mail, several contacts** | *Added 2026-12-25 ([ADR 0096](0096-client-registration-and-document.md)):* the login opens the one contact whose access allows it. With more than one it opens none, answers as above and writes `portal.login.shared_email`. |
| **Session fixation** | Every successful login mints a fresh random session token and replaces the cookie; old cookies cannot be reused. |
| **CSRF** | All portal state-changing routes run inside the `web` middleware group (`PreventRequestForgery`). File uploads use `secure_upload_csrf` (header-only `X-CSRF-TOKEN`/`X-XSRF-TOKEN` + `Sec-Fetch-Site`/`Origin` verification). |
| **IDOR** | Every portal query scopes by `(firm_id, contact_id)` and by the one release rule `LegalCase::released_to_client` (section 3), and uploads and own files also by `portal_requested = true`. Mismatches return `404`. |
| **Cross-firm access** | Firm is resolved exclusively from the request host (`resolve_public_firm`), never from client-supplied parameters. Composite foreign keys `(firm_id, contact_id)` bind all portal tables to `contacts`. |
| **Browser history / caching** | All `/portal*` responses carry `Cache-Control: private, no-store`, `X-Robots-Tag: noindex, nofollow`, and Inertia `encrypt_history(true)` (cleared on logout). |

### 3. Curated, Opt-In Visibility

Nothing is visible in the portal by default:

- **The release rule (`src/models/legal_case/portal.rs`, #519):** a case is visible to its own client when `portal_enabled` is on and the case is neither sealed (`is_sealed`, `strict_seal`) nor `sigiloso`. A `confidencial` case can be released: that level limits who inside the firm sees a case ([ADR 0064](0064-confidentiality-and-lgpd-controls.md)), and it is the default of new cases. Every path uses this rule: case list and page, uploads, own files, document requests and their e-mails, explanations, and the cases the assistant may tell a client about. Turning the portal on for a case in secrecy is refused with a text.
- **Cases (`legal_cases.portal_enabled`, `portal_status_summary_encrypted`):** Staff explicitly enable the portal per case and optionally write a plain-language pt-BR status summary. A database `CHECK (NOT (is_sealed AND portal_enabled))` constraint guarantees a sealed case can never have `portal_enabled = true`. Sealing an enabled case, or making it `sigiloso`, via `LegalCase::write_text` immediately sets `portal_enabled = false`, clears `portal_status_summary_encrypted`, and clears `portal_visible`/`portal_requested` flags on its publications, deadlines, and document requirements. Giving the case to another client does the same and also hides its explanations (ADR 0082). A case that was released as `normal` and is made `confidencial` stays released: its client keeps seeing it.
- **Movements / Publications (`publications.portal_visible`, `portal_summary_encrypted`):** Only publications explicitly flagged `portal_visible = true` with a staff-written or staff-approved plain-language summary (`portal_summary_approved_at IS NOT NULL`) are shown. AI-drafted summaries (`portal_summary_draft_encrypted`) are never shown to clients without human approval (AGENTS.md §5.6).
- **Deadlines (`deadlines.portal_visible`):** Only deadlines flagged `portal_visible = true` are shown, reading dates directly from the deterministic deadline engine (`soft_deadline`, `fatal_deadline`, `kind`, `title`, `completed_at`, `cancelled_at`).
- **Never exposed:** Internal notes, `activity_log`, finance/fees/conflict data, court credentials, opposing parties' personal data, or raw AI outputs.

### 4. Document Requests & Upload Flow

- Reuses #60 (`document_requirements`): staff mark a requirement with `portal_requested = true`, a pt-BR instruction (`portal_instruction_encrypted`), and an optional due date (`portal_due_on`). Setting `portal_requested = true` e-mails the client when the case is released to them, they have an e-mail address and their access is active or invited; otherwise the link would answer 404. Requests made before the release are announced in one e-mail when the case is released (`portal_notified_at` says which ones the client knows of). The e-mail names no request and links to the portal home, so one e-mail speaks for all requests of the client: a request made within 10 minutes of the last e-mail waits for the next one, which leaves when the 10 minutes are over. Staff read that the e-mail is queued, never that it arrived. On a server that writes its e-mails to the log nothing is marked as announced. When the release, the request or the client is gone, a waiting e-mail is cancelled. Only a document of the case's current client can be requested.
- Clients see only open/active requests for the cases released to them and may upload **only against a request** (`POST /portal/solicitacoes/{id}/upload`). Free uploads are not supported.
- Uploads enforce `LimitUploads::megabytes(11)`, `secure_upload_csrf`, bounded in-memory multipart parsing (`MAX_DOCUMENT_BYTES = 10 MiB`), magic-byte MIME sniffing (`vault::sniff_mime`), and AES-256-GCM encryption (`vault::store_bytes`) without persisting user filenames.
- When `effective_erp_ai_enabled` is `true` and the case is not sealed, the upload dispatches `ValidateDocumentRequirement` (`user_id: None`). Clients only see neutral statuses (`Pendente`, `Recebido`, `Em análise`, `Validado`, `Precisa de ajuste: <staff-approved portal_client_message_encrypted>`), never raw AI findings or model metadata.
- **Own files (#519):** the case page lists what the client sent for each request, with date, format and status, and `GET /portal/documentos/{id}/download` returns one of them. `vault_documents.portal_requirement_id`, set only by the portal upload, is the proof that the client sent the file, because staff can link a document of the firm to a request. The client gets the first version, as they sent it, never a version the firm added; not when staff deleted the file or made it `sigiloso`, and only while the case is released and the request stands. Each download writes `portal.document.downloaded` to the audit log.
- **Notices to staff (#519):** an upload notifies the case's responsible lawyer, and an LGPD request from the portal notifies the holders of `lgpd.gerir`, in the inbox and by the member's own e-mail setting (`notify_client_activity`). Contacts from the website, which anybody can cause, send a member at most one immediate e-mail in 10 minutes; the notice in the app is stored for each. The texts are fixed and name no person, case or document.

### 5. Retention, LGPD, and Erasure

- **Audit log (`portal_audit_logs`):** Append-only table protected by database triggers rejecting `UPDATE`, `DELETE`, and `TRUNCATE` unless `actaz.erasure = 'on'`, `actaz.crm_erasure = 'on'`, or `actaz.portal_key_rotation = 'on'` is set transaction-locally. A contact merge (`actaz.crm_merge = 'on'`) may change `contact_id` and nothing else. Retained for 5 years.
- **Daily sweep (`SweepPortal`):** Deletes expired/consumed `portal_login_tokens` and expired/revoked `portal_sessions` older than 24 hours; purges `portal_audit_logs` older than 5 years under `with_erasure`.
- **Contact erasure / anonymization (`crm_retention::erase_contact`):** Revokes all `portal_sessions`, deletes `portal_login_tokens`, deletes `portal_accesses`, and scrubs/deletes `portal_audit_logs` and requirement portal messages.
- **Key rotation (`sealed:rotate-keys`):** Re-wraps all encrypted portal fields (`ip_address_encrypted`, `user_agent_encrypted`, `portal_status_summary_encrypted`, `portal_summary_encrypted`, `portal_summary_draft_encrypted`, `portal_instruction_encrypted`, `portal_client_message_encrypted`).

## Known Limitations

- **ERP Portal Configuration Concurrency:** The ERP portal configuration endpoints (`PUT /erp/juridico/cases/{id}/portal`, `PUT .../publicacoes/{pub_id}/portal`, `PUT .../prazos/{deadline_id}/portal`, and `PUT .../documentos-exigidos/{id}/portal`) currently apply last-write-wins updates without a stale-tab optimistic revision guard (`expected_updated_at` / `revision`). Adding per-record revision tokens is straightforward if concurrent staff edits to portal visibility become common.
