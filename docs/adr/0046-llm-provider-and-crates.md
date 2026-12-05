# ADR 0046: Gemini Provider, Rust Client, and Data Handling

- **Status:** Accepted
- **Date:** 2026-12-05
- **Issue:** [#11](https://github.com/luisfelipeluis49/actaz/issues/11)
- **Related:** [ADR 0006](0006-llm-provider-abstraction.md), [ADR 0010](0010-website-assistant-gemini.md), #54 (LLM audit), #56 (RAG), #57 (multimodal intake)

## Context

ActaZ needs a stable seam for chat, function/tool calls, and embeddings while keeping tests deterministic and credentials server-side. Google Gemini via the Gemini Developer API is the owner's selected initial provider. The provider boundary also carries typed message turns, content parts, and output options so later work can add structured JSON and multimodal inputs without redesigning the interface. Streaming remains future work.

The repository pins `laravel-rust = 0.1.4`, Rust 1.100.1, and currently resolves `reqwest 0.13.5` through the framework. The framework HTTP client's ordinary `.header()` marks Authorization, proxy authorization, and Cookie values sensitive, but not arbitrary API-key headers; requests to Gemini therefore use the framework's re-exported `reqwest` transport through an injectable provider transport. This lets the adapter mark `x-goog-api-key` sensitive and disable redirects while tests use a no-network fake.

## Rust client evaluation

Registry and documentation state checked on 2026-12-05. Release cadence is only a maintenance signal, not a guarantee of support or API stability.

| Option | Capabilities and maintenance | License / MSRV / project fit |
| --- | --- | --- |
| `gemini-genai` 0.4.0 | Unofficial port of Google's Gen AI SDK for the Gemini Developer API. Docs cover chat, streaming, tools, structured output, embeddings, and multimodal APIs; it does not implement Vertex AI. Recent releases make it a credible future option, but it can lag upstream changes. | Apache-2.0; Rust 1.88. Compatible with the compiler, but adds a separate HTTP/testing boundary. [Crate](https://crates.io/crates/gemini-genai/0.4.0), [docs](https://docs.rs/gemini-genai/0.4.0/gemini_genai/). |
| `gemini-rust` 3.0.0 | Community Gemini SDK; its current line uses the Interactions API and provides streaming and function calling. Its public changelog and API are actively evolving. | MIT; no `rust-version` published. It requests `reqwest ^0.12.15`, which would add another reqwest line beside the app's 0.13.5. [Crate](https://crates.io/crates/gemini-rust/3.0.0), [changelog](https://docs.rs/crate/gemini-rust/3.0.0/source/CHANGELOG.md). |
| `genai` 0.7.7 | Multi-provider client with Gemini/Vertex adapters, streaming, tools, multimodal chat, and structured outputs; active releases. | MIT OR Apache-2.0; no declared MSRV on the current stable line. Adds a broad adapter and TLS feature surface for the one chosen provider. [Crate/docs](https://docs.rs/crate/genai/0.7.7), [project](https://github.com/jeremychone/rust-genai). |
| `rig-core` 0.47.2 | Broad LLM application framework with Gemini support, agents/tools, streaming, JSON-schema output, multimodal messages, and embeddings. | MIT; Rust 1.97.1, compatible with 1.100.1. Adds an opinionated framework and separate transport/testing boundary. [Crate and manifest](https://docs.rs/crate/rig-core/0.47.2), [Gemini provider docs](https://docs.rs/rig-core/0.47.2/rig_core/providers/gemini/). |
| Thin REST client using Laravel's `reqwest` re-export | Gemini's Interactions API supports chat, function calls with opaque continuation steps, structured JSON output, and multimodal input; native `embedContent` supports retrieval task types and dimensions. The API key is sent in `x-goog-api-key`. | No additional dependency or license review. Reuses reqwest 0.13.5 already in the framework dependency tree, with a small fakeable transport boundary. We own parsing and must track API changes. [Interactions API](https://ai.google.dev/gemini-api/docs/interactions), [function calling](https://ai.google.dev/gemini-api/docs/function-calling), [thought signatures](https://ai.google.dev/gemini-api/docs/thought-signatures), [structured output](https://ai.google.dev/gemini-api/docs/structured-output), [embeddings](https://ai.google.dev/gemini-api/docs/embeddings). |

## Decision

Keep `LlmProvider` and `FakeLlmProvider` in `src/services/agents/`. Implement Gemini over the Interactions API for chat and function calls, and `embedContent` for embeddings. The adapter's injectable transport marks the API-key `HeaderValue` sensitive, sends it only in a header, disables redirects, and applies a single deadline across chat fallback attempts. Fake transports capture requests and return responses without network access.

The provider contract has typed user/assistant/system messages, assistant-tool-call turns, tool-result turns linked by call ID, provider/model-bound opaque continuation data, extensible content parts, and structured-output options. Gemini continuation steps are kept byte-for-byte as JSON values and replayed unchanged, including thought signatures; a continuation cannot fall back to a different provider/model. Completions return provider/model, finish status, usage, and request ID for the #54 audit. Errors are typed and sanitized; authentication and invalid-request errors stop fallback. Fast uses `thinking_level=low`, Balanced uses `medium`, and Reasoning uses `high`; Reasoning therefore requests a different model behavior even where its configured model ID matches Balanced. Models can be overridden per tier.

Embedding requests identify `RETRIEVAL_QUERY` versus `RETRIEVAL_DOCUMENT` and request an explicit width. The default is 1,536 dimensions, below 2,000, to fit pgvector HNSW/IVFFlat index limits. The adapter rejects zero/over-2,000 widths, wrong-length vectors, non-finite values, and malformed responses. `gemini-embedding-001` supports up to 3,072 dimensions and a 2,048-token input limit; #56 must persist the model and width, use the same space for query/document vectors, and normalize vectors when the selected metric requires it. `gemini-embedding-2` supports multimodal embeddings but uses a different incompatible vector space. [Embedding API and limits](https://ai.google.dev/gemini-api/docs/embeddings).

Configuration uses:

- `GEMINI_API_KEY` — Gemini Developer API key, server-side only.
- `GEMINI_FAST_MODEL`, `GEMINI_BALANCED_MODEL`, `GEMINI_REASONING_MODEL` — per-tier model IDs. Defaults are `gemini-3.5-flash-lite` for Fast and `gemini-3.8-flash` for Balanced and Reasoning. Both stable model pages list 1,048,576 input tokens and 65,536 output tokens; 3.8 Flash supports low/medium/high thinking, while 3.5 Flash-Lite supports low/medium/high and multimodal input. [3.5 Flash-Lite](https://ai.google.dev/gemini-api/docs/models/gemini-3.5-flash-lite), [3.8 Flash](https://ai.google.dev/gemini-api/docs/models/gemini-3.8-flash).
- `GEMINI_CHAT_MODELS` — optional ordered fallbacks tried after the selected tier model.
- `GEMINI_EMBEDDING_MODEL` — defaults to `gemini-embedding-001`.

The app boots when `GEMINI_API_KEY` is absent; AI operations return a typed not-configured result, and the public assistant responds in pt-BR with the team contact path. Test fixtures use only synthetic keys.

Gemini quotas are not constants in application configuration: RPM, input TPM, and RPD vary by project tier and model and are visible in AI Studio. The adapter exposes 429 as a typed rate-limit error with numeric `Retry-After` when provided. [Rate limits](https://ai.google.dev/gemini-api/docs/rate-limits).

## Data protection, residency, and LGPD

### Gemini API service terms

Production must use the Gemini API **Paid Services** through a Google Cloud project with active billing. Google says it does not use paid prompts or responses to improve products and processes this data under its Data Processing Addendum for processor products. The official processor-service list explicitly includes “Gemini API Paid Services.” Google retains prompts, contextual information, and outputs for 55 days for abuse-prevention and required legal/regulatory disclosures; authorized Google staff may review content flagged by safety or abuse systems. The paid-service terms also say data may be transiently stored or cached in any country where Google or its agents operate. Free/unpaid Gemini API quota is prohibited for personal, confidential, or sensitive data: prompts and outputs may be used to improve products and may receive human review. [Gemini Additional Terms, paid service and data use](https://ai.google.dev/gemini-api/terms#paid-services), [abuse monitoring and 55-day retention](https://ai.google.dev/gemini-api/docs/usage-policies), [Google processor service list](https://business.safety.google/services/), [Google processor DPA](https://business.safety.google/processorterms/).

The API-key Gemini Developer API endpoint has no selectable Brazil region or Brazil-only processing commitment. Do not treat a Google Cloud project location or the API key as a residency control.

### Transfer mechanism and disclosure

Treat any personal data sent to Google or processed outside Brazil as an international-transfer issue under LGPD art. 33. Before processing personal data, a firm must document its art. 7 or 11 legal basis **and** accept/confirm Google's processor DPA for Gemini API Paid Services. Under Google's current contracting-entity table, a Brazilian billing address for Gemini API Paid Services contracts with Google Cloud Brasil unless Google agreed otherwise. For that path, the selected transfer safeguard is LGPD art. 33, II(b) and ANPD Resolution 19/2024's standard-contractual-clause mechanism: the Google DPA's LGPD appendix applies its BR SCC Processor-to-Processor (Google Exporter) module to Google-to-subprocessor international transfers when no other valid Brazilian transfer solution is used. If the actual agreement instead names a foreign Google entity as the processor receiving data from the firm, the applicable module is BR SCC Controller-to-Processor. The firm must confirm and record the actual entity, transfer route, DPA coverage, and corresponding unmodified module before enabling personal-data processing; absent this record, no personal data is sent. Resolution 19/2024 also requires a Portuguese, plain-language public transfer notice describing purpose, form, duration, destination, participants, safeguards, and data-subject rights. [LGPD art. 33](https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2018/lei/l13709compilado.htm), [ANPD Resolution 19/2024, art. 9 and clauses](https://www.gov.br/anpd/pt-br/acesso-a-informacao/institucional/atos-normativos/regulamentacoes_anpd/resolucao-cd-anpd-no-19-de-23-de-agosto-de-2024), [Google contracting entity](https://cloud.google.com/terms/google-entity), [Google processor-service list](https://business.safety.google/services/), [Google DPA, LGPD appendix](https://business.safety.google/processorterms/), [Google BR SCCs, P2P Google Exporter](https://business.safety.google/lgpd/terms/sccs/p2p-intra-group/), [Google BR SCCs, C2P](https://business.safety.google/lgpd/terms/sccs/c2p-dpa/).

The privacy page names Google as recipient, says processing may occur outside Brazil, distinguishes the paid service's no-product-improvement term from its 55-day abuse monitoring and possible review, and describes the transfer safeguard. This is a technical decision; each firm must confirm its contractual party, actual transfer route, lawful basis, and disclosures before using personal data.

### Vertex AI comparison and strict data exclusions

Vertex AI uses a Google Cloud project/location endpoint and production authentication should use Application Default Credentials with IAM. API keys are available for testing; they are not categorically unsupported. Vertex publishes model/feature-specific regional endpoints, including `southamerica-east1` (São Paulo), but regional endpoint availability does not itself guarantee that every model operation or stored artifact remains in Brazil. Residency commitments vary by model and operation; the currently documented Gemini embedding models have US/EU multi-region processing commitments, not Brazil. Confirm the exact model, endpoint, DPA, and data location table before switching or making a Brazil-residency commitment. [Vertex locations](https://cloud.google.com/vertex-ai/generative-ai/docs/learn/locations), [Vertex data residency](https://docs.cloud.google.com/gemini-enterprise-agent-platform/resources/data-residency), [ADC authentication](https://cloud.google.com/docs/authentication/application-default-credentials).

**Sealed-case content and court credentials are never sent to the provider for generation or embeddings, and are never retained in LLM audit payloads.** Secrets and credentials are also never sent or logged. There is no firm-opt-in exception for these classes. Before ERP use, #54/#56 must enforce per-firm opt-in, purpose and data-classification gates, minimization/redaction, and an audit record that excludes these prohibited classes. Store only the minimum permitted audit data with access controls and a retention policy; do not retain full prompt/response payloads by default.

## Consequences

- The adapter follows the current Interactions API and preserves opaque tool/thought steps for stateless continuation.
- Provider tests use an injected fake transport; no test sends a network request or depends on an API key.
- A small custom reqwest transport is necessary to mark `x-goog-api-key` sensitive and refuse redirects; framework response fakes are not used for this provider.
- Typed, sanitized errors provide consistent handling for chat and embeddings, but model-specific quota/backoff policies remain the caller's responsibility.
- Per-firm opt-in, legal-basis/transfer-mechanism checks, data classification, redaction, and the #54 audit trail are prerequisites for ERP personal data. Sealed-case content and court credentials remain forbidden without exception.
- Re-evaluate exact Vertex model/region/terms before any residency claim; changing from API key to Vertex alone does not establish Brazil residency.
