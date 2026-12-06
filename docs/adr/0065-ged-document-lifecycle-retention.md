# ADR 0065: GED Document Lifecycle, Versioning, Digitization Metadata, Retention, and Disposal

- **Status:** Accepted
- **Date:** 2026-12-06
- **Issue:** [#65](https://github.com/luisfelipeluis49/actaz/issues/65)
- **Related:** [ADR 0019](0019-retention-and-erasure.md) (Retention & erasure), [ADR 0047](0047-vault.md) (Vault), [ADR 0054](0054-document-upload-validation.md) (Upload validation), [ADR 0062](0062-user-lifecycle-revocation-sod.md) (User lifecycle & SoD), [ADR 0063](0063-lgpd-data-subject-requests.md) (LGPD requests), [ADR 0064](0064-confidentiality-and-lgpd-controls.md) (Confidentiality & LGPD controls)

## Context

The encrypted Vault ([ADR 0047](0047-vault.md)) stores firm-scoped documents with confidentiality levels ([ADR 0064](0064-confidentiality-and-lgpd-controls.md)) and case-based 5-year retention ([ADR 0019](0019-retention-and-erasure.md)). To fulfill the GED (Gestão Eletrônica de Documentos) lifecycle under Law 12.682/2012 and Decree 10.278/2020, ActaZ needs:
- A deterministic document lifecycle (`solicitado` → `rascunho` → `em_revisao` → `aprovado` → `em_assinatura` → `assinado` → `arquivado` → `retencao` → `descartado`) with an append-only audit log and segregation of duties (`DocumentApprove`).
- Immutable, encrypted version history (`vault_document_versions`) with integrity verification.
- Digitization metadata per Decree 10.278/2020 for scanned documents (`digitalizado`).
- Per-category retention policies with legal floors, legal holds, and two-person disposal with an immutable disposal term.

*(Legal choices introduced by this ADR—including the per-category retention floors and default periods, and the staff-recorded outside-platform signature justification—are marked "to be validated by a lawyer before launch".)*

## Decision

### 1. Lifecycle States & Transitions (`vault_documents.lifecycle_state`)

Every Vault document has a `lifecycle_state` (default `'arquivado'` for existing rows and plain uploads so existing Vault, portal, validation, and filing-proof flows remain backward compatible):

| State | Meaning | Allowed `to_state` transitions |
| --- | --- | --- |
| `solicitado` | Requested document awaiting draft/upload | `rascunho`, `em_revisao`, `arquivado` (only if `!requires_review`) |
| `rascunho` | Draft in preparation | `em_revisao`, `aprovado` (only if `!requires_review`), `arquivado` (only if `!requires_review`) |
| `em_revisao` | Under legal/peer review | `rascunho`, `aprovado` |
| `aprovado` | Approved for signing or archiving | `em_assinatura`, `assinado` (signing flow or recorded `"assinado fora da plataforma"`), `arquivado`, `rascunho` |
| `em_assinatura` | Out for signature (#67) | `assinado` (signing flow or recorded `"assinado fora da plataforma"`), `aprovado`, `rascunho` |
| `assinado` | Signed | `arquivado`, `retencao` |
| `arquivado` | Archived / active record | `retencao`, `rascunho`, `em_assinatura` |
| `retencao` | Retention hold / period running | `arquivado` (if not erased), `descartado` (**only** via disposal execution) |
| `descartado` | Disposed (terminal tombstone) | *(none — terminal state; all transitions rejected)* |

- **Review gate:** `firm_security_policies.require_document_review` (and per-document `requires_review`) prevents skipping `em_revisao` → `aprovado` when enabled. New uploads with `requires_review = true` cannot start in `arquivado` (`422`); they must start in `solicitado` or `rascunho`.
- **Explicit reopen (`reabrir`):** `POST /erp/juridico/documentos/{id}/reabrir` reopens `aprovado`, `em_assinatura`, `assinado`, or `arquivado` back to `rascunho` (requiring `documentos.gerir_ciclo`, a mandatory `reason`, and for `assinado` an additional `signed_justification`, always logged to `vault_document_lifecycle_logs`).
- **Outside-platform signature:** Staff transitions to `assinado` require a non-empty justification (persisted as `"assinado fora da plataforma: <reason>"`). Automated ICP-Brasil signing transitions stay in #67. *(To be validated by a lawyer before launch.)*
- **Append-only lifecycle log (`vault_document_lifecycle_logs`):** Protected by a `BEFORE UPDATE OR DELETE OR TRUNCATE` trigger allowing writes only under transaction-local `actaz.erasure = 'on'` (for member removal pseudonymization) or `actaz.vault_key_rotation = 'on'` (for `sealed:rotate-keys` on `reason_encrypted`).
- **Concurrency & RBAC:** Transitions lock the document row `FOR UPDATE`, check optimistic `revision` first (`409` on stale tab), and require `documentos.gerir_ciclo` (`Administrator` by default).
- **Segregation of Duties (`SodRule::DocumentApprove`):** When `firm_id` has more than one active member holding `documentos.gerir_ciclo`, the draft author (`draft_author_id`) cannot be the sole approver (`rascunho`/`em_revisao` → `aprovado`) unless the firm has an active `sod_overrides` entry for `document_approve` (logged as `sod.override_used` / `sod.refused`). When `approvers_count <= 1` and `author == actor`, `transition_document` logs `sod.small_firm_relaxed` to `activity_log`.

### 2. Immutable Versioning (`vault_document_versions`)

- Every document starts at `current_version_number = 1` with a corresponding `vault_document_versions` row.
- **State gate:** Uploading a new version or restoring an older version is allowed only in `solicitado`, `rascunho`, `em_revisao`, or `arquivado` (when `requires_review` is set, uploading/restoring on an `arquivado` document moves it back to `rascunho` and clears `retention_ends_on` with a lifecycle log entry; otherwise it stays `arquivado` and logs the version event). `aprovado`, `em_assinatura`, `assinado`, `retencao`, and `descartado` reject version replacement (`422`) until explicitly reopened via `reabrir`.
- Uploading a new version encrypts the bytes with a fresh AES-256-GCM data key (bound via AAD to `(firm_id, document_id)`), stores a new object on `VAULT_DISK`, inserts an immutable `vault_document_versions` row (`version_number = current + 1`, `sha256`, `size_bytes`, `mime_type`, `uploaded_by_id`, `change_note_encrypted`), decrypts `title_encrypted` under the previous `data_key_encrypted` and re-encrypts it under the new `data_key_encrypted` inside the same locked transaction (`rewrap_title_for_new_data_key`), and updates `vault_documents` to point to the new current version. Other document-level encrypted fields (`digitized_by_name_encrypted`, `digitization_process_encrypted`, `legal_hold_reason_encrypted`, `transcript_encrypted`) use `Encrypted<String>` under `APP_KEY` and are unaffected by data-key updates.
- Restoring an older version decrypts and verifies the target version's plaintext, re-encrypts it under a fresh data key and `storage_path`, re-wraps `title_encrypted` under the new data key, and creates a **new** version (`restored_from_version_id` set). Versions are never overwritten.
- `vault:sweep-orphans` checks both `vault_documents` and `vault_document_versions` so historical versions are never swept while active.
- `sealed:rotate-keys` re-wraps `data_key_encrypted` and `change_note_encrypted` across all non-erased `vault_document_versions` rows under `actaz.vault_key_rotation = 'on'`.

### 3. Decree 10.278/2020 Coverage

| Decree 10.278/2020 Requirement | Status in #65 | Notes |
| --- | --- | --- |
| Document type (`tipo documental`) | Covered | `digitization_document_type` |
| Original format (`nato_digital` vs `digitalizado`) | Covered | `document_origin` |
| Date of digitization (`data da digitalização`) | Covered | `digitized_at` |
| Responsible person (`responsável pela digitalização`) | Covered | `digitized_by_name_encrypted` |
| Integrity hash (`hash` SHA-256) | Covered | `sha256` on document and every version + `verificar-integridade` action |
| Digitization process / location note | Covered | `digitization_process_encrypted` |
| Confidentiality & access audit | Covered | `confidentiality_level` (#74) + `vault_access_logs` + `vault_document_lifecycle_logs` |
| ICP-Brasil digital signature & timestamping | Not covered | Deferred to #67 (ADR 0056) |
| Resolution/DPI hardware validation & OCR | Not covered | Out of scope (no OCR/AI classification) |

*(Coverage and metadata fields to be validated by a lawyer before launch.)*

### 4. Retention Policies, Legal Floors, Legal Holds, and Two-Person Disposal

- **`vault_retention_policies`:** Per-firm retention years by `document_kind`, with statutory/recommended floors enforced in Rust and by DB `CHECK (retention_years >= legal_floor_years)`:

| `document_kind` | Legal floor (years) | Default (years) | Basis (to be validated by a lawyer before launch) |
| --- | --- | --- | --- |
| `petition` | 5 | 5 | LGPD Art. 7º VI / CPC (5 years post-case closure) |
| `evidence` | 5 | 5 | EOAB Art. 25-A / CC Art. 206 §5º II |
| `power_of_attorney` | 5 | 5 | EOAB Art. 25-A / CC Art. 206 §5º II |
| `contract` | 5 | 5 | CC Art. 206 §5º I / EOAB |
| `receipt` | 5 | 5 | Tax/fiscal & EOAB Art. 25-A |
| `other` | 1 | 5 | General firm record (5 years if linked to a case per ADR 0019) |

- **Retention end date (`retention_ends_on`):** Computed deterministically via `add_years_cc132` (`America/Sao_Paulo` civil date). Case-linked documents follow ADR 0019 (`max(5, policy_years)` anchored at `legal_cases.closed_on` when `status IN ('closed', 'archived')`; cleared if reopened). Unlinked documents compute `retention_ends_on` when archived.
- **Legal holds:** `legal_hold = true` (manual hold with encrypted reason) or an open/non-archived linked case blocks disposal. Documents linked to a contact with an active LGPD erasure request (`eliminacao` / `anonimizacao_bloqueio_eliminacao` not terminal) must follow the #76 LGPD workflow first.
- **Disposal queue & two-person approval (`/adm/eliminacao-documentos`):**
  - Requires `documentos.descartar` (`Administrator` by default).
  - Queue listing (`list_due_documents`) checks `VaultDocument::is_visible_to(user)` and redacts titles of inaccessible `sigiloso`/`confidencial` documents to `"Documento restrito #<id>"`. Disposal request items and disposal terms store only `document_id` and `sha256` (never titles or content).
  - Step 1: Request disposal (`vault_disposal_requests` + `vault_disposal_request_items`) for due documents (`retention_ends_on < today` and no hold).
  - Step 2: A **different** user (`approved_by_id != requested_by_id`, SoD without override) approves with `expected_revision` (`409` on stale tab).
  - Inside a single `with_erasure` transaction: creates an immutable `vault_disposal_terms` record (requester, approver, timestamp, encrypted reason, list of `{document_id, sha256, kind}` with **no content or title**), appends `'descartado'` to `vault_document_lifecycle_logs`, clears active references (`rag_chunks`, `document_requirements.vault_document_id`, `data_subject_requests.export_vault_document_id`, `lgpd_governance_records.ripd_vault_document_id`), tombstones linked `filing_proofs` if any, and erases `vault_documents` + all `vault_document_versions` (deleting ciphertext objects and wrapped keys after commit).

### 5. Relation to #66, #67, and #68

- **#66 (Templates & clause library):** Will create initial `rascunho` documents in the Vault and use the versioning & review transitions defined here.
- **#67 (ICP-Brasil e-signature):** Will transition `aprovado` / `em_assinatura` documents to `assinado` via the automated signing flow without needing the staff outside-platform justification.
- **#68 (Expiry/obligation alerts):** Will query `retention_ends_on` and document lifecycle states without altering the state machine.

## Consequences

- Existing plain uploads, Client Portal uploads, validation checklists, and filing-proof migrations default to `lifecycle_state = 'arquivado'` and remain unaffected.
- `sigiloso` (`is_sealed`) behaviour and `src/services/agents/` remain untouched.
- All new encrypted columns are rotated by `sealed:rotate-keys`, pseudonymized on member removal, and covered by LGPD metadata export (#76, excluding `sigiloso` and file content).
- All Vault and Disposal Admin pages render with `.without_ssr()`, `encrypt_history(true)`, and `Cache-Control: private, no-store`.
