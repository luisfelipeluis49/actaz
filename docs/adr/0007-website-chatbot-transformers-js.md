# ADR 0007: In-Browser Website Chatbot with Transformers.js

- **Status:** Superseded by [ADR 0010](0010-website-assistant-gemini.md)
- **Date:** 2026-12-02

## Context

The institutional website requires an interactive FAQ + initial lead-triage chatbot that runs entirely in the visitor's browser without incurring per-message LLM API costs or blocking initial page load (Core Web Vitals).

## Decision

When the institutional website is implemented, the chatbot widget will:
- Lazy-load `@huggingface/transformers` (Transformers.js) only after initial page hydration / user interaction.
- Use `Xenova/multilingual-e5-small` (quantized ONNX) for semantic similarity matching in `pt-BR` against the firm's seeded FAQ entries, cached in browser Cache Storage/IndexedDB.
- Run a deterministic state machine for conversational lead triage (Name, Email, Subject, Description) when FAQ confidence is below threshold or the visitor requests contact, posting to the validated website lead endpoint (`source = "website_chatbot"`).
- Gracefully fall back to the direct contact form if WebGPU and WASM initialization fail.

## Consequences

- Zero server-side inference cost for website FAQ traffic.
- Requires clear `pt-BR` disclaimer that the chatbot does not provide legal advice.
