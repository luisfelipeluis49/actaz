# ADR 0075: PII redaction gate before LLM providers

- **Status:** Accepted
- **Date:** 2026-12-10
- **Issue:** [#213](https://github.com/luisfelipeluis49/actaz/issues/213)
- **Related:** [ADR 0046](0046-llm-provider-and-crates.md) (prerequisite closed here), [ADR 0014](0014-sealed-cases-encryption-and-visibility.md) (sealed cases stay out entirely), [ADR 0048](0048-agent-runtime.md), [ADR 0049](0049-rag-and-firm-memory.md), [ADR 0055](0055-automatic-model-routing.md), [ROPA row 26](../domain/ropa.md)

## Context

ADR 0046 made redaction and minimisation a prerequisite before ERP personal data reaches Gemini. The only redaction was the
sealed-case placeholder. Prompts, tool results and embedding input carried CPF, CNPJ, OAB and CNJ numbers, e-mails and phones as
written. A run makes between 2 and about 70 `complete` calls, is split over two jobs when the plan needs approval, and runs
subtasks concurrently, so any state that lives across calls breaks on resume or under concurrency.

## Decision

**A `RedactingProvider` wraps every `LlmProvider`** (`complete` and `embed`) in `src/services/pii_redaction/` (outside
`src/services/agents/`, which stays at two files). One production factory (`pii_redaction/factory.rs`) is the only code that
calls `GeminiProvider::with_transport` and it returns only wrapped providers. The `RuntimeLlmOverride` fakes are wrapped by the
same factory, so tests see exactly what Gemini would. `tests/llm_redaction_guard.rs` enforces this by scanning `src/`.

**Stateless, per-call map.** On each `complete` the wrapper redacts a copy of the turns and builds a placeholder map for that call
only (`[CPF_1]`, `[CNPJ_1]`, `[OAB_1]`, `[CNJ_1]`, `[EMAIL_1]`, `[PHONE_1]`). Numbering is by first appearance in a fixed walk
order (turns in sequence; content, text parts, then tool arguments), so it is deterministic and prefix-stable as turns are
appended and can be rebuilt in any later job from the stored real text. The map has no `Debug`, `Clone` or `Serialize`, is never
stored, logged or audited, and the outgoing prompt is not retained either (if #54 retains payloads it stores the redacted text).
Equal surface text shares a placeholder; the same value written in two formats gets two placeholders, which keeps the round trip
exact.

**Restore.** Content, citations and tool-call arguments in the response are restored before anything downstream (persistence,
UI, tools) sees them, in a single pass over `[TAG_n]` tokens. A placeholder the model invents (absent from the map) is left
untouched. Tool results are redacted (string values and keys) before they go back to the model. In JSON mode
(`response_mime_type = application/json`) restored values are JSON-escaped, and the e-mail recognizer excludes quotes and
backslashes, so plans and structured answers stay valid. The Gemini `continuation` is provider-owned and passed byte for byte:
it holds the model's own output, which already uses the same placeholders.

**Literal placeholders in the input** (for example a user pasting `[CPF_1]`) are escaped as `[LIT_n]` with the original text in the
map, so they can never restore to the wrong value and come back unchanged.

**Recognizers** reuse `src/support/{br_documents,cnj,oab,br_phone}.rs`: CPF, CNPJ and CNJ need valid check digits (masked or bare),
phones need an assigned DDD and a valid subscriber shape, OAB needs the `OAB` keyword next to a valid section (it has no check
digit), e-mail needs a dotted domain with an alphabetic TLD. Overlaps resolve by earliest start, then longest, then kind.
Recall and false-positive numbers on the synthetic pt-BR fixture are in the PR.

**CNJ policy.** Every CNJ number is replaced by a placeholder on the way out. It is restored in responses and in tool-call
arguments before tools run, if and only if it is in that call's map, that is, it appeared in the conversation. The recommended
split (restore only for cases the user can access) is not implemented in the wrapper because it has no user context and does not
need it: every case-scoped tool takes a case id and resolves it through `resolve_case`, which returns not-found for cases outside
the user's firm and visibility, and no tool accepts a free-text case number. Restoring a number the user typed or a tool returned
discloses nothing new. Access control stays in the tools; the gate guarantees only that Gemini never sees the number.

**Embeddings are one-way.** Indexed chunks and query embeddings are redacted the same way and never restored, so retrieval still
matches. Stored chunk text stays unredacted in the database. Vectors indexed before this change were computed from unredacted
text; they drift slightly against redacted queries until a source is re-indexed (`index_rag_source`). No automatic reindex is
done; run one when convenient.

**Media (image, PDF, audio, video bytes) is not redacted.** Vault transcription and some document-validation requests send the
document itself, and a text gate cannot redact bytes. The document is the LLM input by purpose; those paths stay behind the
existing gates (firm AI opt-in and paid-service flag, ERP AI enabled, unsealed documents only, sealed-case and court-credential
classes never sent, ADR 0046) and the text parts around the media and the transcript text that is embedded or sent onward are
redacted. The decision is recorded here rather than left silent; OCR-then-redact before sending is future work if the firm opt-in
proves too coarse.

**Out of scope.** Names and addresses (NER spike, #214), numbers inside JSON number values, and any UI claim of
"anonimização": the feature is *minimização* of identifiers (LGPD art. 12 and 33 wording: `TODO(legal)` in ROPA, for the #81 round).
[Spike 0214](../spikes/0214-ner-redaction-gate.md) audited `celiudos/legal-bert-lgpd` and recorded a **no-go** verdict on licence, recall, and operational footprint grounds.

## LLM-bound paths (all go through the wrapped provider)

| Path | Code |
| --- | --- |
| Agent runtime: orchestrator, tool steps, synthesiser, and tools (RAG query embeddings) | `src/services/agent_runtime/runner.rs`, `tools.rs` via `jobs/run_agent_session.rs` |
| Agent routing | `src/services/agent_routing/mod.rs` |
| Document validation (text and media) | `src/services/document_validation.rs` via `jobs/validate_document_requirement.rs` |
| RAG index and query embeddings | `src/services/rag/mod.rs` via `rag::gemini_provider_from_env` |
| Vault transcription | `src/services/rag/mod.rs` via `jobs/transcribe_vault_document.rs` |
| Website assistant | `src/services/site_assistant.rs` via `http/handlers/site.rs` |
| WhatsApp assistant | `src/services/whatsapp/assistant.rs` via `jobs/process_whatsapp_webhook.rs` |

## Consequences

- The model sees `[CPF_1]` instead of the number: it cannot reason about the digits (court code in a CNJ number, for instance).
- Existing tests that assert on what a scripted provider received now see placeholders for check-digit-valid identifiers.
- A new LLM path must obtain its provider from the factory; the guard test fails if `GeminiProvider` is built elsewhere.
- The gate is a minimisation measure, not anonymisation: names, addresses and free text still reach the provider.
