# ADR 0051: Full Agent Auditability, Citation Integrity, and Case-Touch Scrubbing

- **Status:** Accepted
- **Date:** 2026-12-05
- **Issue:** [#54](https://github.com/luisfelipeluis49/actaz/issues/54)
- **Related:** [ADR 0048](0048-agent-runtime.md) (ERP Agent Runtime), [ADR 0049](0049-rag-and-firm-memory.md) (RAG), [ADR 0014](0014-sealed-cases-encryption-and-visibility.md) (Sealed cases), [ADR 0019](0019-retention-and-erasure.md) (Retention & erasure), #53 (Plan approval)

## Context

ADR 0048 introduced `agent_sessions`, `agent_runs`, `agent_subtasks`, `agent_messages`, and append-only `agent_tool_calls`. To satisfy AGENTS.md §5.6 (full auditability and source citations) and close LGPD / sealed-case scrubbing gaps:

1. Users and firm auditors need a per-run **Auditoria** timeline showing the plan, every LLM call (tier, provider, model, finish status, tokens, latency, request ID), every tool call (name, argument IDs, outcome, cited refs, touched cases), and the final answer with resolved citations and uncited/fabricated claim warnings.
2. Firm auditors need `agentes.auditar` permission with mandatory access logging (IDs only) and strict cross-firm `404` isolation.
3. Per-run JSON and CSV exports must omit prompt/answer text for non-owners (and omit prose entirely from CSV) with `Cache-Control: private, no-store` and formula-safe CSV escaping.
4. Case erasure (`retention.rs`) and case sealing (`LegalCase::write_text`) previously only scrubbed runs whose `agent_runs.legal_case_id` matched the case, missing unlinked runs that touched the case via tool arguments or `buscar_documentos` RAG hits.
5. Synthesiser outputs containing `[kind:id]` tokens never returned by the run's tools must be flagged as fabricated citations.

## Decision

1. **Permission & Access Logging:**
   - Added `agentes.auditar` permission (`area = 'law'`), granted to `Administrator` by default.
   - `AgentSessionPolicy::audit` permits the session owner (with `agentes.usar`) or any firm user holding `agentes.auditar`. Cross-firm or unauthorized non-owner access returns `404`.
   - Every access or export by a non-owner auditor records an `activity_log` entry (`agent_session.audit_viewed` / `agent_run.audit_exported`) with IDs and format only—never prompt, title, or answer text.

2. **Schema Extensions (`2026_12_05_000510_agent_audit_trail`):**
   - `agent_messages` gains `tier TEXT` and `latency_ms BIGINT`, populated by `runner.rs` for every orchestrator, subagent, and synthesiser call.
   - `agent_tool_calls` gains `cited_refs_json TEXT NOT NULL DEFAULT '[]'` (protected as append-only by `agent_tool_calls_append_only`) and `UNIQUE (firm_id, id)`.
   - `agent_tool_call_cases` (`firm_id`, `tool_call_id`, `run_id`, `legal_case_id`) records every existing firm case ID touched by a tool call (both direct case tools and `buscar_documentos` RAG hits), with `ON DELETE RESTRICT` foreign keys.
   - `agent_tool_call_sources` (`firm_id`, `tool_call_id`, `run_id`, `source_type`, `source_id`, `legal_case_id`, added in `2026_12_06_000800_m4_review_agents_hardening`) records every RAG hit touched by `buscar_documentos`, including unlinked sources (`legal_case_id IS NULL`), with append-only triggers.

3. **Case-Touch Scrubbing on Erasure and Sealing:**
   - `agent_runtime::scrub_runs_for_case` (and `retention::purge_case`) scrubs encrypted payloads across `agent_tool_calls.result_encrypted` (under transaction-local `actaz.erasure = 'on'`), `agent_messages`, `agent_subtasks`, `agent_runs`, and `agent_sessions` for any run linked directly via `legal_case_id` OR linked via `agent_tool_call_cases`.
   - `agent_runtime::scrub_runs_for_source` scrubs the same encrypted payloads for any run linked via `agent_tool_call_sources` when an unlinked source (such as a `firm_memory` or `vault_document`) is deleted or erased.
   - `LegalCase::write_text(..., true)` invokes `scrub_runs_for_case` inside the same database transaction when a case is sealed.

4. **Citation Integrity:**
   - `extract_citations` and `find_fabricated_citations` scan the synthesiser output for `[processo|prazo|publicacao|financeiro|documento|memoria:<id>]` tokens and flag any reference not returned by the run's tools in `StoredCitations.fabricated_citations`.
   - The audit view and exports also cross-check stored citations against `agent_tool_calls.cited_refs_json`.

5. **Audit View & Exports:**
   - `GET /erp/juridico/agentes/{id}/auditoria` renders `Erp/Law/AssistenteAudit` with `without_ssr()`, `encrypt_history(true)`, and `Cache-Control: private, no-store`.
   - `GET /erp/juridico/agentes/{id}/runs/{run_id}/auditoria.json` and `.csv` return `Download` responses with `Cache-Control: private, no-store` and `X-Content-Type-Options: nosniff`. CSV uses `crate::services::timesheets::csv_cell`. JSON includes `prompt` and `answer` only when the requester is the session owner.

## Consequences

- Erasure and sealing now cover unlinked/multi-case runs and RAG hits without losing append-only tool-call metadata.
- Auditors can inspect and export firm agent runs with full accountability and zero prose leakage in non-owner exports.
- Plan-edit history from #53 can be attached to `RunAuditView.plan` when #53 merges.
