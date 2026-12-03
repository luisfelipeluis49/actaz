# ADR 0010: Website Assistant on Google Gemini

- **Status:** Accepted
- **Date:** 2026-12-02
- **Supersedes:** [ADR 0007](0007-website-chatbot-transformers-js.md)

## Context

The in-browser assistant from ADR 0007 downloaded a 118 MB embedding model and about 20 MB of ONNX Runtime before answering. On a first visit the first answer took about two minutes, with no visible progress, and it could only return one of a few seeded FAQ answers. The owner asked for the approach used in `CloverSoftwareDev/leadership-consultancy`: a hosted chat model answering from the company's site content.

That project calls Hugging Face Inference Providers. We tried it first. Its model, `Qwen/Qwen2.5-7B-Instruct`, is no longer served by any provider, and every other model needs pre-paid credits or a PRO subscription (`402`). The owner chose Google Gemini through a Google AI Studio key, which has a free tier.

## Decision

- `POST /chatbot/messages` (rate-limited to 20 per minute) sends the visitor's question and up to 10 earlier turns to Gemini's OpenAI-compatible chat-completions endpoint (`https://generativelanguage.googleapis.com/v1beta/openai/chat/completions`). It goes through `GeminiProvider`, an implementation of `LlmProvider` (ADR 0006).
- Models are tried in order: the ones in `GEMINI_CHAT_MODELS`, or by default `gemini-3.5-flash-lite`, then `gemini-3.5-flash`, with `reasoning_effort: "minimal"`. `gemini-2.5-flash` is closed to new keys (checked 2026-12-02); Google recommends `gemini-3.5-flash-lite`, which answered in under a second in testing. The key is kept only in the server-side `GEMINI_API_KEY`, never in the browser.
- The system prompt (`src/services/site_assistant.rs`) holds the public site's content, the practice areas, and the firm's FAQ. It requires brief pt-BR answers drawn only from that content. It forbids legal advice, case analysis, estimates of deadlines, outcomes or fees, citing laws, and asking for sensitive data. Anything specific goes to the team: the "Prefiro falar com a equipe" lead triage, `/contato`, or `/agendamento`.
- Each exchange is logged to `activity_log` as `website_chatbot.reply`, with the question, reply, model, history size, and latency (AGENTS.md rule 6).
- Without a key, or when every model fails, the endpoint answers `503` with a pt-BR message that points to the team. The lead triage state machine and `POST /chatbot/leads` are unchanged.

## Consequences

- Answers arrive in seconds, with no model download in the browser. Transformers.js is removed.
- Visitor questions leave the firm's servers for Google. On the free tier Google may use prompts and responses to improve its products, and they may be read by human reviewers. The privacy policy says the content goes to Google and may be used this way, and it asks visitors not to write personal data or case details in the assistant. Moving to a paid Cloud Billing project stops that use and needs no code change.
- Free-tier rate limits apply. When they are exceeded, visitors get the fallback that points to the team.
- Generated text can still be wrong. The prompt constrains it, and the activity log lets the firm review what was said.
