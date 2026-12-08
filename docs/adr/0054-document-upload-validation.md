# ADR 0054: Client Document Upload Validation by Agent

- **Status:** Accepted
- **Date:** 2026-12-06
- **Issue:** [#60](https://github.com/luisfelipeluis49/actaz/issues/60)
- **Related:** [ADR 0046](0046-llm-provider-and-crates.md) (LLM provider), [ADR 0047](0047-vault.md) (Vault), [ADR 0048](0048-agent-runtime.md) (Agent runtime), [ADR 0052](0052-multimodal-input.md) (Multimodal input), #62 (Client Portal)

## Context

Documents submitted by clients for a legal case (IDs, proof of address, powers of attorney, corporate contracts, certificates, proof of income) are frequently wrong, illegible, expired, or belong to another person. Before the Client Portal (#62) collects uploads directly from clients, ActaZ needs a reusable validation service and staff-side case checklist ("Documentos exigidos") on top of the encrypted Vault (#59), the `LlmProvider` boundary (#11), multimodal inline content parts (#57), and the firm AI gate (`effective_erp_ai_enabled`, #52).

## Decision

### 1. Requirements Model (`document_requirements` & `document_validation_results`)

1. **`document_requirements`** (firm-scoped, linked to `legal_cases(firm_id, id)` and `contacts(firm_id, id)`, optional `vault_document_id`):
   - `label_encrypted` (encrypted at rest via `Encrypted<String>`), `expected_kind` (`rg_cnh`, `cpf`, `comprovante_residencia`, `procuracao`, `contrato_social`, `certidao`, `comprovante_renda`, `outro`), optional `max_age_days` (`> 0`).
   - `status`: `pendente`, `recebido`, `em_validacao`, `validado`, `requer_atencao`, `recusado`.
   - `manual_validation`: `true` when validated without AI (gate off or sealed case).
   - `reviewed_by_id`, `reviewed_at`, `review_notes_encrypted` record staff confirmation (`validado` or `recusado`).
2. **`document_validation_results`** (firm-scoped, **append-only**):
   - Every validation run inserts a new row; re-validation never overwrites history.
   - Database triggers (`document_validation_results_append_only` and `document_validation_results_no_truncate`) reject `UPDATE`, `DELETE`, and `TRUNCATE` except under transaction-local GUCs `actaz.document_validation_key_rotation` (for `sealed:rotate-keys`), `actaz.erasure`, or `actaz.crm_erasure`.
   - Stores `outcome` (`ok`, `requer_atencao`, `manual`, `sealed`, `error`), `detected_kind`, `kind_matches`, `legibility`, `detected_issue_date`, `detected_expiry_date`, `age_days`, `within_max_age`, `holder_name_matches`, `completeness`, `confidence`, encrypted `issues_json_encrypted` and `summary_encrypted`, plus `provider`, `model`, `finish_reason`, token counts, and `request_id`.

### 2. Validation Service Contract & What Is Sent to the Provider

- **Single entry point:** `document_validation::validate(user, &mut requirement, &vault_document)` (`src/services/document_validation.rs`) checks `DocumentRequirementPolicy::validate` (`documentos.validar`), case visibility via `agent_runtime::resolve_case`, and `effective_erp_ai_enabled`, then dispatches `ValidateDocumentRequirement` (`src/jobs/validate_document_requirement.rs`).
- **Minimal personal data sent:** Only the decrypted Vault document bytes (inline `ContentPart::Document` or `ContentPart::Image`, #57), the expected document kind label, `max_age_days` hint, and `contact.name` (for holder-name matching). Case numbers, court credentials, finance data, CPFs, emails, and phones are never included in the prompt.
- **Structured output schema (`ModelTier::Fast`):** The model returns JSON with `detected_kind` (the 8 kinds or `"indeterminado"`), `legibility` (`ok | poor | unreadable | indeterminado`), `detected_issue_date` (`YYYY-MM-DD | null`), `detected_expiry_date` (`YYYY-MM-DD | null`), `holder_name_matches` (`match | mismatch | indeterminado`), `completeness` (`complete | incomplete | indeterminado`), `confidence` (`high | medium | low | indeterminado`), `issues` (`string[]`), and `summary` (`string`). Anything uncertain must be `"indeterminado"`, never guessed.

### 3. Deterministic Checks in Rust (AGENTS.md §5.5)

`document_validation::evaluate_findings` computes all deterministic rules in Rust:
- `kind_matches`: `None` if `detected_kind == "indeterminado"`, otherwise `Some(detected_kind == requirement.expected_kind)`.
- `age_days`: exact calendar days from `detected_issue_date` to `today` (`America/Sao_Paulo`).
- `within_max_age`: `Some(false)` if `detected_expiry_date < today` or `age_days < 0` or `age_days > max_age_days`; `Some(true)` if within `max_age_days` (or non-expired when no `max_age_days` is set); `None` if dates are missing/indeterminate.
- Any mismatch, expiration, excessive age, poor/unreadable legibility, incomplete document, low/indeterminate confidence, or `"indeterminado"` on required checks sets `outcome = "requer_atencao"` and adds clear pt-BR explanations.

### 4. Human-in-the-Loop Rule

The validation service and background job **never** set `status = 'validado'` or `status = 'recusado'`. Clean findings move the requirement to `recebido`; flagged findings move it to `requer_atencao`. Only an authorized staff member (`documentos.validar`) can confirm `validado` or `recusado` via `POST .../decisao`, recording `reviewed_by_id`, `reviewed_at`, and optional encrypted notes.

### 5. Sealing, AI Gate, Permissions, and Agent Tool

- **AI gate off:** When `effective_erp_ai_enabled` is `false`, `validate()` sets `manual_validation = true`, `status = 'recebido'`, records a `manual` result row, and makes **zero** provider calls.
- **Sealed cases:** `resolve_case` returns `CaseAccess::Sealed`; `validate()` and `execute_validation()` never decrypt the Vault file or call `LlmProvider`, recording a `sealed` notice instead.
- **RBAC & isolation:** New permission `documentos.validar` (`area = 'law'`, granted to `Administrator` by default). All queries are firm-scoped; cross-firm or invisible cases/requirements/documents return `404`.
- **Agent tool:** The `documentos` subagent exposes read-only `documentos_exigidos` (`src/services/agent_runtime/tools.rs`), returning requirement statuses and findings only (never file bytes) and respecting `resolve_case` sealed-case placeholders.

### 6. Retention, Erasure, and Key Rotation

- `sealed:rotate-keys` (`document_validation::rotate_encrypted_fields`) re-wraps `label_encrypted`, `review_notes_encrypted`, `issues_json_encrypted`, and `summary_encrypted`.
- Case sealing (`LegalCase::write_text`), case erasure (`services::retention`), and contact erasure/anonymization (`services::crm_retention`) scrub encrypted labels, notes, findings, and detected dates under transaction-local erasure GUCs (or delete rows on non-client lead erasure). Member removal (`services::member_removal`) scrubs only the departed member's `review_notes_encrypted` on `document_requirements`, leaving `document_validation_results` intact because those findings belong to the client's case documents rather than the staff member who triggered validation.

### 7. Reuse by Client Portal (#62)

When #62 adds client-facing upload endpoints, it only needs to store the uploaded bytes in the Vault (`vault::store_bytes`) linked to the requirement's case and contact, then call `document_validation::validate(&acting_user, &mut requirement, &vault_document)` (or dispatch `ValidateDocumentRequirement` for portal-originated uploads). All gating, sealing, deterministic evaluation, and append-only audit persistence are already handled.
