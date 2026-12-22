# ADR 0048: ERP Agent Runtime with Parallel Specialized Agents

- **Status:** Accepted
- **Date:** 2026-12-05
- **Issue:** [#52](https://github.com/luisfelipeluis49/actaz/issues/52)
- **Related:** [ADR 0046](0046-llm-provider-and-crates.md) (LLM provider), [ADR 0014](0014-sealed-cases-encryption-and-visibility.md) (Sealed cases), [ADR 0017](0017-strict-secrecy-and-sealed-case-view-log.md) (Strict secrecy), [ADR 0047](0047-vault.md) (Vault), #53 (Plan approval), #54 (Audit viewer & citations), #56 (RAG), #57 (Multimodal intake)

## Context

ActaZ needs an internal ERP AI assistant ("Assistente") that can answer questions and prepare proposals over firm data by decomposing a user's request into parallel specialized subtasks and synthesizing a single cited answer. Building on the data-agnostic `LlmProvider` boundary in `src/services/agents/` (ADR 0046), this ADR defines the ERP agent runtime, its safety gates, sealed-case enforcement, concurrency and resource budgets, persistence, key rotation, and retention rules.

In this issue (#52), agents **only read and propose**. Actions that write, send, file, or sign require plan approval (#53).

## Decision

### 1. Gate ("IA no ERP") and RBAC

ERP AI calls are gated by three independent checks, evaluated via a single shared predicate (`agent_runtime::effective_erp_ai_enabled`):

1. **Deployment gate:** `GEMINI_API_KEY` is non-empty and `GEMINI_PAID_SERVICES=true` (`Gemini::is_configured()`).
2. **Firm opt-in ("IA no ERP"):** Stored in `firms.public_site_identity` (`erp_ai_enabled`, `erp_ai_confirmed_on`, `erp_ai_confirmed_by`), reusing the firm's ANPD transfer-mechanism and destination-country declaration. Enabling or disabling uses an explicit administrator confirmation action (`POST /adm/site-identity/{firm_id}/erp-ai`) with the `transfer_settings_revision` stale-tab guard (same pattern as the website assistant in #153). Changing transfer settings requires disabling "IA no ERP" first.
3. **RBAC:** Users must hold the `agentes.usar` permission (seeded and granted to the `Administrator` profile by default).

When the deployment or firm gate is off, the Assistente page renders a pt-BR "não configurado" state and no provider call is ever made.

### 2. Module Separation and Sealed-Case Enforcement

- `src/services/agents/` remains strictly data-agnostic (the #28 guard `llm_paths_cannot_reach_case_or_credential_data` in `tests/sealed_cases.rs` is preserved untouched).
- The ERP runtime lives in `src/services/agent_runtime/`.
- **Single case-context accessor (`agent_runtime::case_context`):** Every tool that accesses case-linked records MUST resolve the case through `case_context::resolve_case(user, firm_id, case_id)`.
  - It resolves `LegalCase::find_visible(user.id, firm_id, case_id)` and checks `LegalCasePolicy::view`. Cross-firm, missing, or non-visible cases return `CaseAccess::NotFound` (404 / not found).
  - If `legal_case.is_sealed` is `true`, `resolve_case` NEVER reads `legal_case.text()`, `sealed_text`, `secrecy_lift_decision`, or any court credentials; it returns `CaseAccess::Sealed { id }` and tools return the fixed placeholder `"Processo restrito"` (`SEALED_PLACEHOLDER`).
  - A structural test in `tests/agent_runtime.rs` scans `src/services/agent_runtime/` to verify that no other file references `LegalCase`, `legal_cases`, `CourtCredential`, `court_credentials`, `sealed_text`, or `secrecy_lift_decision`.

### 3. Runtime Architecture, Registry, and Budgets

1. **Background execution:** Creating a session or posting a new run persists `agent_runs` (`status = 'queued'`) and dispatches `RunAgentSession` (`src/jobs/run_agent_session.rs`), returning immediately. Tests run with `QUEUE_CONNECTION=sync` and an injected scripted `LlmProvider` (fail-closed `NoNetworkGeminiTransport` by default).
2. **Orchestrator (`ModelTier::Balanced`):** Produces a structured JSON plan of 1–4 subtasks, each assigned to a registered agent type.
3. **Fixed Agent Registry:**
   - `processo`: Case summary (title, CNJ, status, court, practice area, parties) and linked publications (`processo` tools: `get_case_summary`, `list_case_publications`).
   - `prazos`: Reads deterministic deadlines (`Deadline` rows: `soft_deadline`, `fatal_deadline`, `kind`, `workflow_status`, `calculation` rule version). Agents **never** compute or modify deadlines (AGENTS.md §5.5) (`prazos` tools: `list_case_deadlines`).
   - `financeiro`: Case financial summary (fee agreements, fee events, linked receivable titles, expenses), gated by `finance.view` permission (`financeiro` tools: `get_case_financial_summary`).
   - `documentos`: Vault document metadata only (`id`, `kind`, `mime_type`, `size_bytes`, `created_at`, decrypted title for unsealed cases), gated by `law.vault.view` permission (`documentos` tools: `list_case_documents`).
4. **Parallel Subagents & Budgets:**
   - Subtasks execute concurrently via `futures_util::future::join_all` bounded by a `tokio::sync::Semaphore` (max 4 concurrent subtasks).
   - Each subagent has a strict tool allowlist and a maximum of **8 tool steps** (`MAX_TOOL_STEPS = 8`).
   - Each run enforces a wall-clock **time budget** (`DEFAULT_RUN_TIMEOUT = 100s`, of which the last quarter belongs to the synthesiser; ADR 0046 has all the limits) and a shared atomic **token budget** (`DEFAULT_TOKEN_BUDGET = 100_000` tokens).
   - **Partial failure isolation:** One failed subagent marks its subtask `failed` without aborting sibling subtasks or the run; the synthesiser receives the failure notice and reports what is missing (`run.status = 'partial'`).
5. **Synthesiser (`ModelTier::Balanced`):** Merges subtask outputs into a single pt-BR answer, instructed to cite record IDs (`[processo:ID]`, `[prazo:ID]`, `[publicacao:ID]`, `[financeiro:ID]`, `[documento:ID]`) for legal claims. Citations are extracted, linked to ERP routes where applicable, and uncited legal claims are flagged. It also receives the run's proposals with their state at that moment (approved, rejected, pending), and is told never to ask for confirmation in the text: the user decides on the cards, sometimes while the answer is being written (#426).

### 4. Persistence, Encryption at Rest, Key Rotation, and Retention

Five firm-scoped tables store runtime state and audit trails:

- `agent_sessions` (`firm_id`, `user_id`, `legal_case_id`, `title_encrypted`) — private to `user_id` (`AgentSessionPolicy` enforces `session.user_id == user.id` and `session.firm_id == firm_id`; cross-firm or another user's session returns `404`).
- `agent_runs` (`firm_id`, `session_id`, `user_id`, `legal_case_id`, `status`, `prompt_encrypted`, `plan_json_encrypted`, `answer_encrypted`, `citations_json_encrypted`, `error_code`, `token_budget`, `tokens_used`, `started_at`, `finished_at`).
- `agent_subtasks` (`firm_id`, `run_id`, `agent_type`, `status`, `objective_encrypted`, `output_encrypted`, `error_message`, `steps_used`, `tokens_used`).
- `agent_messages` (`firm_id`, `session_id`, `run_id`, `subtask_id`, `role`, `content_encrypted`, `provider`, `model`, `finish_reason`, `input_tokens`, `output_tokens`, `thought_tokens`, `total_tokens`, `request_id`).
- `agent_tool_calls` (`firm_id`, `run_id`, `subtask_id`, `tool_name`, `argument_ids_json`, `outcome`, `result_encrypted`) — **append-only** via database `BEFORE UPDATE OR DELETE OR TRUNCATE` trigger.

All prompts, plans, outputs, messages, citations, and tool results are encrypted at rest with `laravel::crypt::Encrypted<String>` (AES-256-GCM under `APP_KEY`) and rotated by `sealed:rotate-keys` (`src/console/sealed_keys.rs`).

**Retention and Erasure:**
- Sessions and runs are user-private and firm-scoped; user removal revokes access immediately.
- Case erasure (#105) and retention sweeps (as well as member removal) scrub encrypted payloads across `agent_sessions`, `agent_runs`, `agent_subtasks`, `agent_messages`, and `agent_tool_calls.result_encrypted` (under the transaction-local `actaz.erasure` GUC) while keeping `agent_tool_calls` append-only audit metadata (IDs, tool name, outcome, timestamp) intact.
- Session pages render with Inertia `encrypt_history(true)` and `Cache-Control: private, no-store`.

## Consequences

- `src/services/agents/` stays untouched and data-agnostic.
- Sealed-case content and court credentials cannot reach any LLM provider or stored agent transcript.
- Parallel subagents overlap concurrently while respecting semaphore, step, time, and token budgets.
- Future issues (#53 plan approval, #54 audit viewer, #56 RAG, #57 multimodal) build directly on `agent_sessions`, `agent_runs`, `agent_subtasks`, `agent_messages`, and `agent_tool_calls`.
