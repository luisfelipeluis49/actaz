# ADR 0050: Agent Plan Review, Approval, and Proposed Actions

- **Status:** Accepted
- **Date:** 2026-12-05
- **Issue:** [#53](https://github.com/luisfelipeluis49/actaz/issues/53)
- **Related:** [ADR 0048](0048-agent-runtime.md) (Agent runtime), [ADR 0049](0049-rag-and-firm-memory.md) (RAG & firm memory), [ADR 0047](0047-vault.md) (Vault), [AGENTS.md §5.6](../../AGENTS.md)

## Context

In [ADR 0048](0048-agent-runtime.md), the ERP agent runtime planned and executed subtasks in a single pass with read-only tools. Per `AGENTS.md §5.6` ("agents may propose; humans MUST approve anything filed in court, sent externally, or signed"), users need to review, edit, and approve the orchestrator's plan before subagents run, and agents need a safe way to propose concrete ERP actions (creating a case task, saving a draft document in the Vault, or proposing a firm-memory entry) without ever executing writes directly.

## Decision

### 1. Plan Review Gate (`aguardando_aprovacao`) and Revision Guard

1. **Default pause before execution:** After `run_orchestrator` produces 1–4 `SubtaskPlan` items, `execute_run_with_budgets` persists `plan_json_encrypted`, increments `plan_revision` to `1`, records an initial `AgentPlanRevision` (`action = 'planned'`), and—unless the firm opt-in `erp_ai_auto_run_read_only` is enabled—sets `agent_runs.status = 'aguardando_aprovacao'` and returns immediately with **zero** provider calls for subtasks or synthesis.
2. **Owner-only edit, reorder, approve, and cancel:**
   - The session owner (`AgentSession::find_owned` + `AgentSessionPolicy::view`; cross-firm or other user returns `404`) can edit objectives, add or remove subtasks within `1..=4` using registered `SubagentType` values, reorder subtasks, **Aprovar e executar**, or **Cancelar**.
   - Every plan mutation (`PUT .../plan`), approval (`POST .../plan/aprovar`), and cancellation (`POST .../plan/cancelar`) locks the `agent_runs` row `FOR UPDATE`, verifies `status = 'aguardando_aprovacao'`, and checks `plan_revision` against the submitted revision. A stale tab is rejected with a pt-BR validation error.
   - Each edit, approval, and cancellation increments `plan_revision` and inserts an append-only row into `agent_plan_revisions` (`user_id`, `revision`, `action`, `before_plan_encrypted`, `after_plan_encrypted`, `created_at`). Database triggers block plain `UPDATE`, `DELETE`, and `TRUNCATE` on `agent_plan_revisions` except during `actaz.agent_key_rotation` or `actaz.erasure`.
3. **Resuming after approval:** Approval sets `status = 'queued'`, `plan_approved_by_id`, and `plan_approved_at`, then dispatches `RunAgentSession`. `execute_run_with_budgets` atomically claims the run via `UPDATE agent_runs SET status = 'running' WHERE firm_id = $1 AND id = $2 AND status = 'queued' RETURNING id` and returns early if 0 rows match, preventing duplicate or retried jobs (or cancelled runs) from executing twice. On the second pass (`plan_approved_at.is_some()`), `execute_run_with_budgets` skips `run_orchestrator` and executes the persisted (possibly edited) `plan_json_encrypted`.

### 2. Firm Setting: "Executar sem revisão de plano"

- Stored in `firms.public_site_identity.erp_ai_auto_run_read_only` (default `false`), managed exclusively by firm administrators (`FirmPolicy::manage_site_identity`) at `POST /adm/site-identity/{firm_id}/erp-ai-auto-run` with an explicit confirmation checkbox (`confirmed = true`, recording `erp_ai_auto_run_confirmed_on` and `erp_ai_auto_run_confirmed_by`) and the `transfer_settings_revision` stale-tab guard.
- When `true`, read-only plans execute immediately after `run_orchestrator` without pausing at `aguardando_aprovacao`, persist `plan_auto_approved = true` on `agent_runs`, and subagents run in **strictly read-only mode**: `read_only_tool_definitions_for` omits all `propose_*` tools from the model's tool list, and `execute_tool_with_mode` / `execute_proposal_tool` reject any `propose_*` call server-side (`outcome = 'denied'`) even on a retry/re-execution.
- Disabling "IA no ERP" also resets `erp_ai_auto_run_read_only` to `false`.
- This setting **never** bypasses human approval for proposed actions.

### 3. Proposed Actions (`agent_proposals`)

1. **Proposal tools only:** Subagents receive three proposal tools:
   - `propose_case_task`: proposes a `Task` (`area = 'law'`) linked to a visible, unsealed case.
   - `propose_vault_draft`: proposes saving a plain-text draft (`text/plain`) as a `VaultDocument` linked to a visible, unsealed case (`vault::prepare_text_document` + `vault::insert_prepared`).
   - `propose_firm_memory`: proposes a `FirmMemory` entry (`firm` or `personal` scope).
   - No tool exists to send externally, file in court, or sign.
2. **Sealed-case exclusion:** Before recording any proposal, `tools::execute_proposal_tool` resolves `legal_case_id` via `case_context::resolve_case`. If `CaseAccess::Sealed`, no `AgentProposal` row is created and the tool returns `SEALED_PLACEHOLDER` (`"Processo restrito"`).
3. **Human approval & idempotency:**
   - Each proposal is stored encrypted (`title_encrypted`, `payload_encrypted`) with `status = 'pending'`.
   - Rejecting (`POST .../propostas/{id}/rejeitar`) marks the proposal `rejected` inside a transaction with an `agent_proposal.rejected` activity event; nothing is written to `tasks`, `vault_documents`, or `firm_memories`.
   - Approving (`POST .../propostas/{id}/aprovar`) enforces the approving user's underlying policy (`TaskPolicy::create` + `can_view_linked_case`, `VaultDocumentPolicy::upload`, or `FirmMemoryPolicy::create` + `FirmMemoryPolicy::approve`), re-verifies `CaseAccess::Open`, locks the `agent_proposals` row `FOR UPDATE` (`status = 'pending'`, returning `409` on replay/double-click), executes the creation + `record_activity` + proposal status update in a single transaction, and dispatches `IndexRagSource` after commit for Vault/memory records.

### 4. Encryption, Key Rotation, and Erasure

- `agent_plan_revisions` and `agent_proposals` encrypt sensitive payloads with `Encrypted<String>` (`APP_KEY`).
- `sealed:rotate-keys` (`agent_runtime::rotation`) re-wraps both tables.
- Case erasure (`services::retention`) and member removal (`services::member_removal`) scrub encrypted payloads under `actaz.erasure = 'on'` while preserving append-only audit metadata.
- Session pages continue to render with `encrypt_history(true)` and `Cache-Control: private, no-store`.

## Consequences

- Unapproved plans cannot trigger subagent or synthesiser LLM calls.
- All plan edits and approvals are auditable and tamper-evident.
- Every side effect in the ERP executes strictly as the approving human user through existing policies and transactions.
