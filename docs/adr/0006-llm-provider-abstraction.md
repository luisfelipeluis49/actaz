# ADR 0006: Provider-Agnostic LLM Abstraction

- **Status:** Accepted
- **Date:** 2026-12-02

## Context

ActaZ will orchestrate specialized legal AI agents (drafting, triage, RAG, document validation, model routing) while keeping vendor lock-in low and tests deterministic without live API calls.

## Decision

Define a provider-agnostic async Rust trait (`LlmProvider`) in `src/services/agents/` covering:
- Chat completions (with structured tool calls)
- Text embeddings (for future `pgvector` RAG)
- Model routing metadata (task tier → model selection)

Provide a deterministic `FakeLlmProvider` for local development and automated tests. No live external LLM calls are made in M0.

## Consequences

- Handlers, jobs, and workflows depend only on `LlmProvider`, never on a specific vendor SDK.
- All future provider implementations must log inputs, selected model, tool calls, and citations for auditability.
