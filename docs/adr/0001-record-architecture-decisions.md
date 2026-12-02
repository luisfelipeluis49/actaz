# ADR 0001: Record Architecture Decisions

- **Status:** Accepted
- **Date:** 2026-12-02

## Context

ActaZ spans legal compliance, multi-tenant SaaS, AI agent orchestration, and a rapidly evolving beta web framework. Future engineers and AI agents need durable, searchable context on why structural choices were made.

## Decision

We will record significant architectural, integration, and compliance decisions as Markdown files under `docs/adr/NNNN-short-title.md` following Michael Nygard's ADR format (Status, Date, Context, Decision, Consequences).

## Consequences

- Every PR introducing a new subsystem, external dependency, or cross-cutting pattern must include or reference an ADR.
- Superseded decisions remain in history with their status updated to `Superseded by ADR XXXX`.
