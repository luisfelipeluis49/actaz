# ADR 0046: Gemini Provider, Rust Client, and Data Handling

- **Status:** Accepted
- **Date:** 2026-12-05
- **Issue:** [#11](https://github.com/luisfelipeluis49/actaz/issues/11), [#404](https://github.com/luisfelipeluis49/actaz/issues/404) (attempts and time limits)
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

Keep `LlmProvider` and `FakeLlmProvider` in `src/services/agents/`. Implement Gemini over the Interactions API for chat and function calls, and `embedContent` for embeddings. The adapter's injectable transport marks the API-key `HeaderValue` sensitive, sends it only in a header, disables redirects, and applies one time budget to all attempts of a request. Fake transports capture requests and return responses without network access.

The provider contract has typed user/assistant/system messages, assistant-tool-call turns, tool-result turns linked by call ID, provider/model-bound opaque continuation data, extensible content parts, and structured-output options. Gemini continuation steps are kept byte-for-byte as JSON values and replayed unchanged, including thought signatures; a continuation cannot fall back to a different provider/model. Completions return provider/model, finish status, usage, and request ID for the #54 audit. The adapter maps allowlisted Gemini error codes to sanitized types: a model-specific `model_not_found` can fall back, while authentication, invalid requests, billing failures, and exhausted quota stop fallback; rate limits include retry information when supplied. Fast uses `thinking_level=low`, Balanced uses `medium`, and Reasoning uses `high`; Reasoning therefore requests a different model behavior even where its configured model ID matches Balanced. Models can be overridden per tier.

Embedding requests identify `RETRIEVAL_QUERY` versus `RETRIEVAL_DOCUMENT` and request an explicit width. The default is 1,536 dimensions, below 2,000, to fit pgvector HNSW/IVFFlat index limits. The adapter rejects zero/over-2,000 widths, wrong-length vectors, non-finite values, and malformed responses. `gemini-embedding-001` supports up to 3,072 dimensions and a 2,048-token input limit; #56 must persist the model and width, use the same space for query/document vectors, and normalize vectors when the selected metric requires it. `gemini-embedding-2` supports multimodal embeddings but uses a different incompatible vector space. [Embedding API and limits](https://ai.google.dev/gemini-api/docs/embeddings).

Configuration uses:

- `GEMINI_API_KEY` — Gemini Developer API key, server-side only.
- `GEMINI_PAID_SERVICES` — must be explicitly `true`, along with a non-empty key and the current firm's published intake identity, explicit assistant opt-in, recorded confirmation date/user, transfer-mechanism enum, and nonblank destination declaration, before website chat sends requests to Google; otherwise AI reports not configured. The privacy page and chat handler share this effective predicate.
- `GEMINI_FAST_MODEL`, `GEMINI_BALANCED_MODEL`, `GEMINI_REASONING_MODEL` — per-tier model IDs. Defaults are `gemini-3.5-flash-lite` for Fast and `gemini-3.8-flash` for Balanced and Reasoning. Both stable model pages list 1,048,576 input tokens and 65,536 output tokens; 3.8 Flash supports low/medium/high thinking, while 3.5 Flash-Lite supports low/medium/high and multimodal input. [3.5 Flash-Lite](https://ai.google.dev/gemini-api/docs/models/gemini-3.5-flash-lite), [3.8 Flash](https://ai.google.dev/gemini-api/docs/models/gemini-3.8-flash).
- `GEMINI_CHAT_MODELS` — models asked after the selected tier's model failed, in this order. The Fast model when unset; a blank value counts as unset. `none` switches the fallback off.
- `GEMINI_EMBEDDING_MODEL` — defaults to `gemini-embedding-001`.

The app boots when `GEMINI_API_KEY` is absent or `GEMINI_PAID_SERVICES` is false; AI operations return a typed not-configured result, and the public assistant responds in pt-BR with the team contact path. The reqwest transport is only supplied by the production container binding, tests replace it with a fail-closed transport, and direct provider construction always requires an explicit transport. Test fixtures use only synthetic keys. Public-chat audits store provider/model, finish status, usage, and request ID; question and response text are excluded.

Gemini quotas are not constants in application configuration: RPM, input TPM, and RPD vary by project tier and model and are visible in AI Studio. The adapter returns typed rate-limit and quota errors with retry information when the response includes it. [Rate limits](https://ai.google.dev/gemini-api/docs/rate-limits), [Gemini API error codes](https://ai.google.dev/gemini-api/docs/api-errors), [troubleshooting](https://ai.google.dev/gemini-api/docs/troubleshooting).

## Attempts, time limits, and cut answers

Added on 2026-12-22 ([#404](https://github.com/luisfelipeluis49/actaz/issues/404)). On that day `gemini-3.8-flash` failed in all 9 measured calls, with a server error after 0.4 to 2 seconds or with no answer within 25, while `gemini-3.5-flash-lite` answered 10 of 11. Each error ended the request of the person who waited.

**Attempts.** The client asks a model up to three times when the error passes by itself: a server error, no answer in time, or a rate limit. It waits 1 s after the first failure and 2 s after the second, each with up to a quarter more at random. A `Retry-After` of at most 10 s replaces a shorter pause. When it is longer, or when the wait would leave the next model too little time, that model is asked at once. An unknown model, an answer that cannot be read, and an answer cut before its first word also go to the next model at once. A wrong key, missing billing, an exhausted daily quota, and a refused request end the request with the first call. A continuation of tool calls stays on its model and only gets the attempts, and so do embeddings.

**Fallback.** Without `GEMINI_CHAT_MODELS` the Fast model is asked after the Balanced and the Reasoning one. A Fast request then has no other model.

**Time.** All attempts, pauses, and models of a request share one budget. An attempt gets at most 40 % of it while others can follow, and all the time left when it is the last one. While another model can answer, a model that hung is not asked again. These are all the limits:

| What | Limit | One attempt | Set by |
| --- | --- | --- | --- |
| Website chat and any other call inside a web request; WhatsApp answers; embeddings | 25 s | 10 s | `PROVIDER_CALL_BUDGET`, the default |
| Plan, step, and final answer of an assistant run; document validation | 60 s, in a run at most the time left minus 1 s | 24 s | `JOB_CALL_BUDGET` |
| Vault transcription | 45 s | 18 s | `TRANSCRIPTION_BUDGET`; its job is stopped after 60 s |
| Classifier of an assistant run | 10 s | 4 s | `CLASSIFIER_BUDGET` |
| Plan and steps of a run together | 75 s | | three quarters of `DEFAULT_RUN_TIMEOUT`; the rest belongs to the final answer |
| One pass of a run | 100 s | | `DEFAULT_RUN_TIMEOUT` |
| The job of a run or of a document validation | 120 s | | `timeout` of the job; a sweep that closes stalled runs must not be faster |

**Output.** `max_output_tokens` includes the model's thoughts. When they use it up, the interaction ends with the status `incomplete` and a cut or empty text. The assistant's plan, steps, and final answer get 8,192 tokens, its classifier 1,024; other calls keep what they ask for, or 1,024. In a run a cut answer is an error: a cut plan does not become a plan of one step, and a cut final answer is not stored. A cut step is done again one tier up ([ADR 0055](0055-automatic-model-routing.md)).

**What is stored.** A failed call stores one word for the kind of error, never the provider's message or the request. The run's error code tells the person whether to try again later or to call the administrator. When all steps of a run failed for the same reason, the run gets the code of that reason.

| Error | `agent_messages.finish_reason` | `agent_runs.error_code` |
| --- | --- | --- |
| Server error, no connection | `unavailable` | `provider_unavailable` |
| No answer in time | `timeout` | `provider_unavailable`, or `time_budget_exceeded` when the run's own time ended |
| Rate limit | `rate_limited` | `provider_unavailable` |
| Daily quota | `quota` | `provider_account` |
| Key missing or refused, billing | `account` | `provider_account` |
| Unknown model | `model_unavailable` | `provider_error` |
| Refused request | `refused` | `provider_error` |
| Unreadable answer, tool calls that were not offered | `invalid_response` | `provider_error` |
| Answer cut at the output limit | `incomplete` | `provider_error` |

Older rows hold `error` or `timeout`.

## Data protection, residency, and LGPD

### Gemini API service terms

Production must use the Gemini API **Paid Services** through a Google Cloud project with active billing. Google says it does not use paid prompts or responses to improve products and processes this data under its Data Processing Addendum for processor products. The official processor-service list explicitly includes “Gemini API Paid Services.” Google retains prompts, contextual information, and outputs for 55 days for abuse-prevention and required legal/regulatory disclosures; authorized Google staff may review content flagged by safety or abuse systems. The paid-service terms also say data may be transiently stored or cached in any country where Google or its agents operate. Free/unpaid Gemini API quota is prohibited for personal, confidential, or sensitive data: prompts and outputs may be used to improve products and may receive human review. [Gemini Additional Terms, paid service and data use](https://ai.google.dev/gemini-api/terms#paid-services), [abuse monitoring and 55-day retention](https://ai.google.dev/gemini-api/docs/usage-policies), [Google processor service list](https://business.safety.google/services/), [Google processor DPA](https://business.safety.google/processorterms/).

The API-key Gemini Developer API endpoint has no selectable Brazil region or Brazil-only processing commitment. Do not treat a Google Cloud project location or the API key as a residency control.

### Transfer mechanism and disclosure

Treat any personal data sent to Google or processed outside Brazil as an international-transfer issue under LGPD art. 33. Before processing personal data, a firm must document its art. 7 or 11 legal basis **and** accept/confirm Google's processor DPA for Gemini API Paid Services. Under Google's current contracting-entity table, a Brazilian billing address for Gemini API Paid Services contracts with Google Cloud Brasil unless Google agreed otherwise. For that path, the selected transfer safeguard is LGPD art. 33, II(b) and ANPD Resolution 19/2024's standard-contractual-clause mechanism: the Google DPA's LGPD appendix applies its BR SCC Processor-to-Processor (Google Exporter) module to Google-to-subprocessor international transfers when no other valid Brazilian transfer solution is used. If the actual agreement instead names a foreign Google entity as the processor receiving data from the firm, the applicable module is BR SCC Controller-to-Processor. The firm remains responsible for checking its actual contracting entity, transfer route, DPA coverage, legal basis, and applicable unmodified clause module before processing; the application records an administrator's confirmation date and user id, not the supporting legal documents. Resolution 19/2024 also requires a Portuguese, plain-language public transfer notice describing purpose, form, duration, destination, participants, safeguards, and data-subject rights. [LGPD art. 33](https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2018/lei/l13709compilado.htm), [ANPD Resolution 19/2024, art. 9 and clauses](https://www.gov.br/anpd/pt-br/acesso-a-informacao/institucional/atos-normativos/regulamentacoes_anpd/resolucao-cd-anpd-no-19-de-23-de-agosto-de-2024), [Google contracting entity](https://cloud.google.com/terms/google-entity), [Google processor-service list](https://business.safety.google/services/), [Google DPA, LGPD appendix](https://business.safety.google/processorterms/), [Google BR SCCs, P2P Google Exporter](https://business.safety.google/lgpd/terms/sccs/p2p-intra-group/), [Google BR SCCs, C2P](https://business.safety.google/lgpd/terms/sccs/c2p-dpa/).

For the website assistant, a firm administrator first saves a transfer-mechanism enum value—initially only “Cláusulas-padrão contratuais da ANPD (Res. 19/2024), incorporadas aos termos de processamento de dados do Google”—and an editable destination declaration. Its default is “Estados Unidos e demais países onde o Google mantém infraestrutura.” Google's Gemini API terms disclose no fixed country for an individual request; the public data-center locations page describes infrastructure but is not a routing guarantee. The assistant stays off if either stored value is missing or blank. Enabling and disabling use a separate explicit administrator action; only an actual transition records an ids-only audit event. Ordinary identity saves preserve opt-in state, confirmer, and date. The privacy page displays the values stored for that firm, including the configured destination declaration and the selected mechanism, and the same effective predicate as chat requires the paid deployment gate, firm opt-in, complete transfer fields, and published intake identity. [Google processor terms](https://business.safety.google/processorterms/), [Google data-center locations](https://datacenters.google/locations/).

The privacy page reports whether processing is currently enabled using the same effective predicate as chat. When active, it names Google as processor, describes the kinds of input sent, explains that Gemini terms publish no fixed per-request country and that the API-key path has no Brazil-region guarantee, displays the firm's stored destination declaration and transfer-mechanism value, distinguishes paid-service product-improvement terms from 55-day retention and possible review, and provides links to Google's terms and public data-center locations. It tells users to exercise LGPD arts. 17/18 rights through the firm's privacy contact channel and includes the right to petition the ANPD under Resolution 19/2024 art. 17 §2. Each firm administrator must confirm and document the actual contractual party, transfer route, lawful basis, and disclosures before enabling personal-data processing; the application records the confirmation date and administrator user id, not the supporting legal documents.

### Vertex AI comparison and strict data exclusions

Vertex AI uses a Google Cloud project/location endpoint and production authentication should use Application Default Credentials with IAM. API keys are available for testing; they are not categorically unsupported. Vertex publishes model/feature-specific regional endpoints, including `southamerica-east1` (São Paulo), but regional endpoint availability does not itself guarantee that every model operation or stored artifact remains in Brazil. Residency commitments vary by model and operation; the currently documented Gemini embedding models have US/EU multi-region processing commitments, not Brazil. Confirm the exact model, endpoint, DPA, and data location table before switching or making a Brazil-residency commitment. [Vertex locations](https://cloud.google.com/vertex-ai/generative-ai/docs/learn/locations), [Vertex data residency](https://docs.cloud.google.com/gemini-enterprise-agent-platform/resources/data-residency), [ADC authentication](https://cloud.google.com/docs/authentication/application-default-credentials).

**Sealed-case content and court credentials are never sent to the provider for generation or embeddings, and are never retained in LLM audit payloads.** Secrets and credentials are also never sent or logged. There is no firm-opt-in exception for these classes. The website assistant now enforces per-firm opt-in and an ids-only transfer-confirmation audit. Before ERP use, #54/#56 must add purpose and data-classification gates, minimization/redaction (**closed for identifiers by [ADR 0075](0075-pii-redaction-gate.md), #213**; names and addresses remain open, #214), and audit records that exclude these prohibited classes. Store only the minimum permitted audit data with access controls and a retention policy; do not retain full prompt/response payloads by default.

## Consequences

- The adapter follows the current Interactions API and preserves opaque tool/thought steps for stateless continuation.
- Supported Files API media maps to Interactions `document`, `image`, `audio`, or `video` content blocks by MIME type; unsupported types fail before transport. Gemini's documented video MIME types are `video/mp4`, `video/mpeg`, `video/mov`, `video/avi`, `video/x-flv`, `video/mpg`, `video/webm`, `video/wmv`, and `video/3gpp`. [Supported video formats](https://ai.google.dev/gemini-api/docs/video-understanding#supported-formats).
- Provider tests use an injected fake transport; no test sends a network request or depends on an API key.
- A small custom reqwest transport is necessary to mark `x-goog-api-key` sensitive and refuse redirects; framework response fakes are not used for this provider.
- Typed, sanitized errors provide consistent handling for chat and embeddings. The client repeats passing errors itself; a caller only chooses the time budget and the output limit.
- Per-firm opt-in, legal-basis/transfer-mechanism checks, data classification, redaction (identifier redaction **closed by [ADR 0075](0075-pii-redaction-gate.md)**), and the #54 audit trail are prerequisites for ERP personal data. Sealed-case content and court credentials remain forbidden without exception.
- Re-evaluate exact Vertex model/region/terms before any residency claim; changing from API key to Vertex alone does not establish Brazil residency.
