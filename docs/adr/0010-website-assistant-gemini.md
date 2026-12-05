# ADR 0010: Website Assistant on Google Gemini

- **Status:** Accepted
- **Date:** 2026-12-02
- **Supersedes:** [ADR 0007](0007-website-chatbot-transformers-js.md)

## Context

The in-browser assistant from ADR 0007 downloaded a 118 MB embedding model and about 20 MB of ONNX Runtime before answering. On a first visit the first answer took about two minutes, with no visible progress, and it could only return one of a few seeded FAQ answers. The owner asked for the approach used in `CloverSoftwareDev/leadership-consultancy`: a hosted chat model answering from the company's site content.

That project calls Hugging Face Inference Providers. We tried it first. Its model, `Qwen/Qwen2.5-7B-Instruct`, is no longer served by any provider, and every other model needs pre-paid credits or a PRO subscription (`402`). The owner chose Google Gemini through a Gemini API key; production use is restricted to the paid service on a Cloud project with active billing, as recorded in ADR 0046.

## Decision

- `POST /chatbot/messages` (rate-limited to 20 per minute) sends the visitor's question and up to 10 earlier turns to the Gemini Interactions API (`https://generativelanguage.googleapis.com/v1beta/interactions`). It goes through `GeminiProvider`, an implementation of `LlmProvider` (ADR 0006). The API key is a sensitive header; redirects are disabled.
- Models are selected by tier using `GEMINI_FAST_MODEL`, `GEMINI_BALANCED_MODEL`, and `GEMINI_REASONING_MODEL`, with defaults `gemini-3.5-flash-lite` and `gemini-3.8-flash`. Fast, Balanced, and Reasoning set low, medium, and high thinking levels, respectively; `GEMINI_CHAT_MODELS` supplies optional fallbacks. The key is kept only in the server-side `GEMINI_API_KEY`, never in the browser. ADR 0046 records current model and API behavior.
- The system prompt (`src/services/site_assistant.rs`) holds the public site's content, the practice areas, and the firm's FAQ. It requires brief pt-BR answers drawn only from that content. It forbids legal advice, case analysis, estimates of deadlines, outcomes or fees, citing laws, and asking for sensitive data. Anything specific goes to the team: the "Prefiro falar com a equipe" lead triage, `/contato`, or `/agendamento`.
- Each exchange is logged to `activity_log` as `website_chatbot.reply`, with the question, reply, model, history size, and latency (AGENTS.md rule 6). Sealed-case content, court credentials, and secrets are prohibited from provider requests and audit payloads.
- Without a key, or when every model fails, the endpoint answers `503` with a pt-BR message that points to the team. The lead triage state machine and `POST /chatbot/leads` are unchanged.

## Consequences

- Answers arrive in seconds, with no model download in the browser. Transformers.js is removed.
- Visitor questions leave the firm's servers for Google. Production requires Gemini API Paid Services: Google does not use paid prompts and responses to improve products, but retains prompts, context, and responses for 55 days for abuse monitoring and legal/regulatory disclosures; authorized Google staff may review flagged content, and data may be processed or transiently stored outside Brazil. The privacy page identifies Google, this international processing, the transfer safeguard, and the abuse-monitoring period. Do not use unpaid quota for production personal data; see ADR 0046 for the LGPD transfer preconditions.
- Free-tier rate limits apply. When they are exceeded, visitors get the fallback that points to the team.
- Generated text can still be wrong. The prompt constrains it, and the activity log lets the firm review what was said.
