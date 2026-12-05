# ADR 0010: Website Assistant on Google Gemini

- **Status:** Accepted
- **Date:** 2026-12-02
- **Supersedes:** [ADR 0007](0007-website-chatbot-transformers-js.md)

## Context

The in-browser assistant from ADR 0007 downloaded a 118 MB embedding model and about 20 MB of ONNX Runtime before answering. On a first visit the first answer took about two minutes, with no visible progress, and it could only return one of a few seeded FAQ answers. The owner asked for the approach used in `CloverSoftwareDev/leadership-consultancy`: a hosted chat model answering from the company's site content.

That project calls Hugging Face Inference Providers. We tried it first. Its model, `Qwen/Qwen2.5-7B-Instruct`, is no longer served by any provider, and every other model needs pre-paid credits or a PRO subscription (`402`). The owner chose Google Gemini through a Gemini API key; production use is restricted to the paid service on a Cloud project with active billing, as recorded in ADR 0046.

## Decision

- `POST /chatbot/messages` (rate-limited to 20 per minute) sends the visitor's question and up to 10 earlier turns to the Gemini Interactions API (`https://generativelanguage.googleapis.com/v1beta/interactions`) only when the deployment has a Gemini API key, the paid-services master switch is on, and a firm administrator has enabled the assistant for that firm after recording its transfer-basis confirmation. Otherwise, it returns the existing handoff response without contacting Google. It goes through `GeminiProvider`, an implementation of `LlmProvider` (ADR 0006). The API key is a sensitive header; redirects are disabled.
- Models are selected by tier using `GEMINI_FAST_MODEL`, `GEMINI_BALANCED_MODEL`, and `GEMINI_REASONING_MODEL`, with defaults `gemini-3.5-flash-lite` and `gemini-3.8-flash`. Fast, Balanced, and Reasoning set low, medium, and high thinking levels, respectively; `GEMINI_CHAT_MODELS` supplies optional fallbacks. The key is kept only in the server-side `GEMINI_API_KEY`, never in the browser. ADR 0046 records current model and API behavior.
- The system prompt (`src/services/site_assistant.rs`) holds the public site's content, the practice areas, and the firm's FAQ. It requires brief pt-BR answers drawn only from that content. It forbids legal advice, case analysis, estimates of deadlines, outcomes or fees, citing laws, and asking for sensitive data. Anything specific goes to the team: the "Prefiro falar com a equipe" lead triage, `/contato`, or `/agendamento`.
- Each exchange is logged to `activity_log` as `website_chatbot.reply` with provider, model, finish reason, usage, and request id only. Visitor question and reply text are never stored in the activity log. Firm-level enablement and transfer-basis confirmation are audited with firm/user ids and event kinds only (AGENTS.md rule 6). Sealed-case content, court credentials, and secrets are prohibited from provider requests and audit payloads.
- Without all three gates, or when every model fails, the endpoint answers `503` with a pt-BR message that points to the team. The lead triage state machine and `POST /chatbot/leads` are unchanged.

## Consequences

- Answers arrive in seconds, with no model download in the browser. Transformers.js is removed.
- Visitor messages leave the firm's servers only when the deployment paid-services master switch and that firm's administrator-controlled setting are on. Under Google's paid Gemini API terms, prompts and responses are not used to improve products but may be logged for up to 55 days for abuse monitoring, safety, and required legal or regulatory disclosures. Google states that content may be processed or stored transiently in any country where Google or its agents maintain facilities; the API-key path does not guarantee Brazil-region processing. The privacy page identifies Google, the destination scope, the transfer mechanism, and the abuse-monitoring period. See [ADR 0046](0046-llm-provider-and-crates.md) for the LGPD transfer preconditions.
- When a firm administrator enables the assistant, they record their confirmation date and user id. The privacy page continues to show the processing details conditionally and names the Google and ANPD source terms. The audit event contains only firm/user ids and an event kind.
- Generated text can still be wrong. The prompt constrains it, and the activity log records metadata for each call without retaining the conversation text.
