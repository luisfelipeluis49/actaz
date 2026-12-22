# ADR 0055: Automatic Model Selection and Routing

- **Status:** Accepted
- **Date:** 2026-12-06
- **Issue:** [#55](https://github.com/luisfelipeluis49/actaz/issues/55)
- **Related:** [ADR 0046](0046-llm-provider-and-crates.md) (LLM provider and tiers), [ADR 0048](0048-agent-runtime.md) (Agent runtime), [ADR 0051](0051-agent-audit.md) (Agent audit), [ADR 0052](0052-multimodal-input.md) (Multimodal input)

## Context

ADR 0046 defines three provider tiers (`Fast`, `Balanced`, `Reasoning`) with per-tier Gemini models, thinking levels, and ordered fallback models. Previously, `src/services/agent_runtime/runner.rs` hard-coded `Balanced` for the orchestrator and synthesiser and `Fast` for subagents, while `src/services/rag/mod.rs` hard-coded `Fast` for vault transcription.

ActaZ needs a single deterministic routing policy that:
1. Picks the appropriate tier per call purpose and coarse request features without making an extra model call on the default path.
2. Respects an optional user-selected mode (`Automático`, `Rápido`, `Equilibrado`, `Raciocínio profundo`).
3. Escalates once to the next tier up when a subtask fails structured/unusable output or hits its step limit without an answer.
4. Enforces firm-level administrator limits (maximum tier and optional monthly token budget).
5. Records full routing audit metadata per LLM call without storing sensitive prompt or case data in routing records.

## Decision

### 1. Module Separation and Sealed-Case Isolation

- `src/services/agents/` remains strictly at 2 files and data-agnostic (`tests/sealed_cases.rs` guard untouched).
- `src/services/agent_runtime/` remains at 6 files (`tests/agent_runtime.rs` guard untouched).
- The routing policy lives in `src/services/agent_routing/mod.rs`, which accepts only `RoutingPurpose`, coarse `RoutingFeatures` (input character count, attachment presence, tool steps used, retry count, user mode, read-only flag, per-tier multimodal capability), `FirmRoutingSettings`, and `FirmMonthlyUsage`. It never queries `LegalCase`, `CourtCredential`, or sealed case data.

### 2. Default Routing Table

`agent_routing::select(purpose, features, firm_settings, usage)` evaluates rules deterministically:

| Purpose | Condition | Default Tier | Reason Code |
| --- | --- | --- | --- |
| `classificador` | Always | `Fast` | `default_classifier` |
| `validacao_documento` | Always | `Fast` | `default_document_check` |
| `transcricao` | Always | `Fast` | `default_transcription` |
| `orquestrador` | Standard | `Balanced` | `default_orchestrator` |
| `orquestrador` | Classifier = `complexo` | `Reasoning` | `classifier_complex_orchestrator` |
| `sintetizador` | Standard | `Balanced` | `default_synthesiser` |
| `sintetizador` | Classifier = `complexo` | `Reasoning` | `classifier_complex_synthesiser` |
| `subagente(<tipo>)` | Simple lookup | `Fast` | `default_subagent_lookup` |
| `subagente(<tipo>)` | `has_attachments = true` | `Balanced` | `default_multimodal` |
| `subagente(<tipo>)` | `estimated_input_chars >= 12000` | `Balanced` | `default_large_input` |
| `subagente(<tipo>)` | `tool_steps_used >= 4` | `Balanced` | `default_multi_step` |
| `subagente(<tipo>)` | Classifier = `complexo` | `Balanced` | `classifier_complex_subagent` |
| `outro` | Standard / multimodal | `Balanced` | `default_other` / `default_multimodal` |

An explicit `UserRoutingMode` (`rapido`, `equilibrado`, `raciocinio_profundo`) overrides the default rule (`user_mode_*`) before firm caps and budget checks are applied. Multimodal calls never route to a tier whose `supports_multimodal_per_tier` entry is `false`; if no allowed tier supports multimodal, `select` returns `Err(RoutingBlocked::MultimodalUnsupportedWithinCap)`.

### 3. Escalation Rules

In `agent_runtime::runner::run_subtask`, if a subtask at tier `T` returns an unusable provider response (`LlmError::InvalidResponse`, `LlmError::InvalidToolCalls`, an answer cut at the output limit, or empty content with no tool calls) or hits `max_tool_steps` without producing an answer, the runner retries **at most once** (`retry_count = 1`) at the next tier up (`Fast -> Balanced -> Reasoning`), resetting turns to the initial `[system, user]` pair. Escalation never exceeds `firm_settings.max_tier` and never repeats if the previous attempt was already at the cap.

### 4. Relation to ADR 0046 Provider Fallbacks

Repeated attempts and the fallback to another model remain inside `GeminiProvider` (ADR 0046). By default the Fast model follows the Balanced and the Reasoning one; `GEMINI_CHAT_MODELS` replaces it. The runtime compares `completion.model` against the configured primary model for the chosen tier and records `fallback_used = true` on `agent_messages` when a fallback model served the request.

### 5. Firm Limits, Monthly Usage Accounting, and Optional Classifier

- `firms.public_site_identity` stores `ai_max_tier` (default `Reasoning`), `ai_monthly_token_budget` (`None` = unlimited), `ai_classifier_enabled` (default `false`), `ai_limits_confirmed_on`, and `ai_limits_confirmed_by`.
- `POST /adm/site-identity/{firm_id}/ai-limits` is admin-only (`FirmPolicy::manage_site_identity`), firm-scoped (`404` cross-firm), protected by `transfer_settings_revision`, and logged to `activity_log` with IDs/settings only.
- Monthly usage is aggregated per firm for the current `America/Sao_Paulo` calendar month (`created_at >= (date_trunc('month', ... AT TIME ZONE 'America/Sao_Paulo') AT TIME ZONE 'America/Sao_Paulo')`), keeping queries sargable on `agent_messages_firm_created_at` and `ai_usage_events_firm_created_at`. Usage sums `agent_messages.total_tokens` (runtime calls) plus `ai_usage_events.total_tokens` (non-runtime calls: Vault transcription and document validation; append-only with `actaz.erasure = 'on'` escape hatch and no prompt/document/case PII).
- Inside an active run, `runner.rs` passes `base_usage + tokens_spent_so_far_in_this_run` into `select()` for orchestrator, subtasks, and synthesiser so mid-run spend triggers degradation/refusal immediately.
- **Concurrent runs (accepted soft-budget race):** Because concurrent runs for the same firm do not hold a distributed lock across provider calls, two runs starting simultaneously near the monthly ceiling may each spend up to one run's `DEFAULT_TOKEN_BUDGET` (`100_000` tokens) before observing each other's persisted `agent_messages` totals. This soft-budget race is accepted and bounded by per-run `token_budget` limits.
- When `usage.tokens_used >= budget`:
  - Read-only work (`is_read_only = true`, provided `Fast` supports any attachments) degrades to `ModelTier::Fast` (`degraded = true`, `reason_code = "degraded_budget_exhausted"`).
  - Non-read-only work (or multimodal when `Fast` is unsupported) is refused with `RoutingBlocked::MonthlyBudgetExhausted` and a pt-BR error message.
- When `ai_classifier_enabled` is `true` and `user_mode` is `Automático`, `run_orchestrator` runs `classify_prompt` (`ModelTier::Fast`) on the user prompt text only (never case data) to classify complexity as `simples | moderado | complexo`.

### 6. Audit Fields (`2026_12_06_000710_add_agent_model_routing`)

- `agent_runs.routing_mode` records the user-selected mode (`automatico`, `rapido`, `equilibrado`, `raciocinio_profundo`).
- `agent_messages` gains `requested_tier`, `routing_purpose`, `routing_reason_code`, `routing_capped`, `routing_degraded`, `routing_escalated`, and `fallback_used`. Failed and timed-out LLM calls (`classify_prompt`, `run_orchestrator`, `call_subtask_llm`, `run_synthesiser`, including failed first attempts before escalation) also insert an `agent_messages` row with empty content, the word of the error as `finish_reason` (ADR 0046), `latency_ms`, and the full `RoutingDecision` metadata.
- `ai_usage_events` (`firm_id`, `purpose`, `tier`, `model`, `total_tokens`, `created_at`) records append-only token accounting for provider calls outside the agent runtime (`transcricao`, `validacao_documento`).
- `AssistenteAudit` and the JSON/CSV exports in `agent_audits.rs` expose these fields with pt-BR labels.

## Consequences

- Default agent runs use `Fast` for simple subagent lookups and `Balanced` for orchestration, synthesis, and multimodal calls without extra classification latency.
- Firms can bound cost via `ai_max_tier` and `ai_monthly_token_budget` with deterministic degradation or refusal.
- Document validation (#60) and Vault transcription (#57) both route through `agent_routing::select(...)` (`ValidacaoDocumento` and `Transcricao`).
