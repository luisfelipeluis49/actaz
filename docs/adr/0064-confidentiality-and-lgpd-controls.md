# ADR 0064: Confidentiality Levels, Access Logging, Break-Glass, Account Hardening, and LGPD Governance

- **Status:** Accepted
- **Date:** 2026-12-06
- **Issue:** [#74](https://github.com/luisfelipeluis49/actaz/issues/74)
- **Related:** [ADR 0014](0014-sealed-cases-encryption-and-visibility.md) (Sealed cases), [ADR 0017](0017-strict-secrecy-and-sealed-case-view-log.md) (Strict secrecy), [ADR 0019](0019-retention-and-erasure.md) (Retention & erasure), [ADR 0047](0047-vault.md) (Vault), [ADR 0048](0048-agent-runtime.md) (Agent runtime), [ADR 0062](0062-user-lifecycle-revocation-sod.md) (User lifecycle & SoD), [ADR 0063](0063-lgpd-data-subject-requests.md) (LGPD requests)

## Context

ActaZ already enforces strict sealed-case isolation (`is_sealed`, Art. 189 CPC), AES-256-GCM encryption at rest, key rotation (`sealed:rotate-keys`), and per-firm RBAC. To meet Art. 46 LGPD (technical and administrative security measures), Art. 48 LGPD (incident communication), and Art. 34 EOAB (lawyer confidentiality), the ERP needs a governance layer covering:
- Client-confidential (`confidencial`) access scoping between `normal` and `sigiloso`.
- Append-only access logging for `confidencial` cases and Vault documents.
- Audited, time-bounded break-glass access for `confidencial` cases (never for `sigiloso`).
- Account and session hardening (TOTP 2FA, recovery codes, failed-login throttling, idle/max session limits, password rules).
- Bulk export gating (`exportar.dados`) and per-user rate limiting.
- Security incident register (Art. 48 LGPD), LGPD controller governance records (DPO, RIPD), and a live security posture checklist.

## Decision

### 1. Confidentiality Levels (`normal`, `confidencial`, `sigiloso`)

- `legal_cases` and `vault_documents` gain `confidentiality_level` (`normal`, `confidencial`, `sigiloso`).
- `sigiloso` corresponds to the existing `is_sealed = true` behaviour and **always wins**: `LegalCase::visible_to` evaluates sealed cases exclusively through `case_members`, `law.cases.all.view`, or non-strict `law.cases.sealed.manage`. Sealed cases and `sigiloso` Vault documents remain excluded from RAG (at indexing, transcription, and query time) and all LLM paths (`agent_runtime::case_context`, `tool_list_case_documents`, and `document_validation`).
- `confidencial` cases (the firm-configurable default for newly created cases via `law::cases::store`) are visible only to the case team (`responsible_user_id` or `case_members`), active non-expired `break_glass_requests` grantees, or holders of `confidencial.ver_todos` / `law.cases.all.view`. Non-team users receive `404`. The level is about members of the firm: a `confidencial` case that staff release stays visible to its own client in the portal (#519, [ADR 0058](0058-client-portal.md)), and changing `normal` to `confidencial` withdraws no release. It does end what the WhatsApp assistant tells about the case ([ADR 0060](0060-whatsapp-ai-assistant.md)). A `sigiloso` case can never be released. `VaultDocument::is_visible_to` is enforced across Vault, case document pickers/requirements, RAG hit verification, and agent tools.
- Lowering a case or Vault document's confidentiality level requires a recorded `reason` and is logged in `activity_log`.
- *Added 2026-12-25 (#519):* the case page and the form of a new case change the level and the team of a case that is not sealed. This needs `LegalCasePolicy::manage_access`: `law.cases.manage` and **standing** access (responsible lawyer, team, `confidencial.ver_todos` or `law.cases.all.view`). A break-glass grant is not standing access, so its holder can't lower the level, change the team, choose the responsible lawyer or seal the case; otherwise 24 hours would become permanent. No new permission was added: whoever may edit a case and is part of it decides who works on it. A permission of its own would leave most lawyers unable to share their case, which was the problem. Details: [cases.md](../domain/cases.md).

### 2. Confidential Access Log & Break-Glass

- `confidential_access_logs` is append-only (protected by a `BEFORE UPDATE OR DELETE OR TRUNCATE` trigger allowing erasure/pseudonymization only under transaction-local `actaz.erasure = 'on'`), recording `open` and `download` events for `confidencial` cases and Vault documents without storing content.
- Retention is **5 years** after access or after the linked case's final archiving, whichever is later (matching `sealed_case_views`). Member removal pseudonymizes `user_id` to `NULL` and sets `user_pseudonym`.
- `break_glass_requests` allows a firm member with `law.cases.view` to request emergency access to a `confidencial` case with a mandatory encrypted justification. Any case the user cannot request break-glass on (nonexistent, cross-firm, `sigiloso`, or `normal`) returns the same `404` so `sigiloso` existence is never leaked. A partial unique index (`WHERE status IN ('pending', 'approved')`) plus a `409` guard prevents duplicate open/active requests and notification spam. Approval requires an admin (`adm.users.manage`, `equipe.gerir`, or `confidencial.ver_todos`) or the case lead (`responsible_user_id`), **never the requester** (SoD), uses optimistic `revision` locking (`409` on stale tab), notifies the case team via `in_app_notifications`, and sets `expires_at` (default 24h) enforced at read time in SQL (`expires_at > NOW()`). Member suspension and removal (`user_lifecycle::revoke_member_access`) immediately revoke pending/approved break-glass grants; reactivation never restores a prior grant.

### 3. Account & Session Hardening

- `firm_security_policies` stores per-firm defaults (`default_case_confidentiality_level`, `default_vault_confidentiality_level`), `idle_timeout_minutes`, `max_session_age_hours`, `require_2fa_for_admins`, `min_password_length`, `require_password_complexity`, `anpd_notification_deadline_text`, `last_key_rotation_at`, `last_key_rotation_skipped` (how many values of the installation that rotation left out, #519), and `backups_note`.
- `user_two_factor` stores AES-256-GCM encrypted TOTP secrets and SHA-256 hashed single-use recovery codes, covered by `sealed:rotate-keys` and deleted on member removal when no active firm membership remains. Enrolment (`start_two_factor` rejects `409` when already enabled) and disabling require `current_password` and revoke all other sessions (`sessions`). Password changes also revoke other sessions. A lost second factor: ADR 0062, amendment of 2026-12-25 (#519).
- Failed logins use atomic `INSERT ... ON CONFLICT DO UPDATE` counters in `login_attempts` (5 failures -> 15-minute lockout). 2FA challenges use atomic `FOR UPDATE` attempt counters in `user_two_factor` and `Throttle::per_minute(10)`.
- `ensure_active_membership` runs across every authenticated staff surface (`/erp/*`, `/adm/*`, `/seguranca/*`, uploads, and JSON routes), enforcing per-firm idle/max session limits server-side and redirecting admins without 2FA to `/seguranca/2fa` when `require_2fa_for_admins` is enabled (skipping the redirect on `/seguranca/2fa*`). Switching `current_firm_id` re-evaluates the new firm's security policy on the next request.

### 4. Bulk Export Guard (`exportar.dados`)

- Bulk CSV/JSON exports (CRM contacts, Finance titles/cash flow/book/invoicing/accountant books/client funds, Timesheets, Agent audits for non-owners, and Access review) require `exportar.dados`, enforce an atomic per-user rate limit (`10` exports/minute via `pg_advisory_xact_lock` + `INSERT ... SELECT WHERE count < 10 RETURNING id` on `export_logs`), neutralize CSV formula injection, and log row counts.

### 5. Security Incident Register, LGPD Governance & Security Posture

- `security_incidents` and append-only `security_incident_events` track Art. 48 LGPD incidents, containment measures (encrypted), checklist state, and a deterministic 3-business-day reference timer for ANPD communication. *(Legal choice to be validated by a lawyer before launch: the 3-business-day ANPD deadline is configurable text and not hard-coded legal advice; no automatic ANPD submission is performed.)*
- `lgpd_governance_records` stores the firm's DPO/Encarregado contact (surfaced on `/privacidade`), RIPD document uploaded via the secure Vault path, and 12-month review reminder state.
- `/adm/seguranca/postura` renders a read-only checklist derived from live firm settings without exposing secrets.

## Consequences

- `sigiloso` (`is_sealed`) behaviour and `src/services/agents/` remain completely unchanged.
- All new encrypted columns are rotated by `sealed:rotate-keys` and covered by member removal and retention sweeps.
- All ADM and 2FA pages use `.without_ssr()`, `encrypt_history(true)`, and `Cache-Control: private, no-store`.
