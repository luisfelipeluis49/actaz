# ADR 0060: WhatsApp Cloud API Integration and AI Assistant

- **Status:** Accepted
- **Date:** 2026-12-06
- **Issue:** [#61](https://github.com/luisfelipeluis49/actaz/issues/61)
- **Related:** [ADR 0021](0021-crm-intake-and-consent.md) (CRM intake & consent), [ADR 0030](0030-crm-retention-and-erasure.md) (CRM retention & erasure), [ADR 0046](0046-llm-provider-and-crates.md) (LLM provider & LGPD transfer gate), [ADR 0048](0048-agent-runtime.md) (Agent runtime), [ADR 0055](0055-automatic-model-routing.md) (Automatic model routing), [ADR 0057](0057-whatsapp-cloud-api-onboarding.md) (WhatsApp onboarding & webhook security), [ADR 0058](0058-client-portal.md) (Client portal visibility)

## Context

ActaZ needs its first live WhatsApp channel built on Meta's WhatsApp Business Platform (Cloud API) per the accepted decisions in [ADR 0057](0057-whatsapp-cloud-api-onboarding.md): manual per-firm WABA (BYO), a single ActaZ platform Meta App (one `WHATSAPP_APP_SECRET`), tenant routing by `phone_number_id`, and each firm storing its own System User access token. On top of this transport, ActaZ provides an AI assistant for initial lead intake and portal-scoped client case queries, plus a staff inbox for manual replies inside the 24-hour customer service window.

## Decision

### 1. Transport (`src/services/whatsapp/`)

- Preserve `WhatsappClient` and `FakeWhatsappClient` for zero-network tests.
- Add `MetaWhatsappClient` over `reqwest` with an injectable `WhatsappTransport` (`NoNetworkWhatsappTransport` in `testing` env, `ReqwestWhatsappTransport` in production), HTTP redirects disabled, and `Authorization: Bearer <token>` marked sensitive (`HeaderValue::set_sensitive(true)`).
- Support `send_text`, `send_template` (`pt_BR`), and `download_media`.
- Map Meta Graph API error codes (including `130429` throughput rate limit and `131056` pair rate limit) to typed `WhatsappError` variants with retryability and exponential backoff hints.

### 2. Data Model (`2026_12_06_001100_create_whatsapp_assistant`)

Four firm-scoped tables:

- `whatsapp_connections`: one dedicated Cloud API number per firm (`firm_id` unique, `phone_number_id` unique, `waba_id`, `display_phone_number`, `access_token_encrypted`, `verify_token_encrypted`, `status`, `revision` optimistic lock, `configured_by_user_id`, `configured_at`, `last_webhook_at`, `last_error_code`). Tokens are encrypted with `laravel::crypt::Encrypted<String>` and never returned after save.
- `whatsapp_webhook_events`: idempotent inbox keyed by `(firm_id, wamid)` storing `phone_number_id`, `payload_encrypted`, `event_timestamp`, `status` (`queued`, `processing`, `processed`, `failed`), `attempts`, `last_error`, `processed_at`.
- `whatsapp_threads`: one thread per `(firm_id, phone_hash)` with `contact_id` (composite FK to `contacts(firm_id, id)`), `phone_encrypted`, `contact_name_encrypted`, `opted_in_at`, `opted_out_at`, `window_expires_at`, `last_inbound_at`, `last_message_at`, `needs_human_attention`, `auto_reply_sent_at` (when the current window got its fixed answer, #519), and `ai_intake_state_encrypted`. `phone_hash` on `whatsapp_threads`, `whatsapp_webhook_events`, and `whatsapp_hourly_turn_caps` is a firm-scoped keyed blind index (`HMAC-SHA256` derived from `APP_KEY` with label `actaz.whatsapp.phone-hash.v1`, #228) so an offline database dump cannot correlate or brute-force Brazilian phone numbers. `whatsapp_hourly_turn_caps` is an ephemeral 24-hour flood guard with no plaintext phone column, so it does not need backfill or key rotation and expires within 24 hours. By contrast, `contact_consents.text_hash` hashes only static `pt-BR` consent notice boilerplate text (from `resources/consent/2026-12-04.v1.json` and the hardcoded WhatsApp prompt), not personal data, so it stays plain SHA-256.
- `whatsapp_messages`: firm-scoped message log linked to `thread_id` and optionally `contact_id`, with `wamid` (unique per firm when present), `direction` (`inbound` | `outbound`), `message_type` (`text` | `template` | `fallback` | `media`), `sender_kind` (`contact` | `assistant` | `staff` | `system`), `sender_user_id`, `body_encrypted`, `template_name`, `window_expires_at`, `event_timestamp`, `delivery_status`, `error_code`.

### 3. Webhook Pipeline & Security

- `GET /webhooks/whatsapp`: validates `hub.mode == "subscribe"` and compares `hub.verify_token` in constant time (`subtle::ConstantTimeEq`) against `whatsapp_connections.verify_token_encrypted` (or configured fallback), returning `hub.challenge` as `text/plain` `200 OK` or `403`.
- `POST /webhooks/whatsapp`: reads raw request bytes, validates `X-Hub-Signature-256` (`sha256=<hex>` HMAC-SHA256 over raw bytes using `WHATSAPP_APP_SECRET`) in constant time, looks up `whatsapp_connections` by `phone_number_id`, persists each message event into `whatsapp_webhook_events` (`ON CONFLICT (firm_id, wamid) DO NOTHING`), enqueues `ProcessWhatsappWebhook`, and returns `200 OK` immediately. Unknown `phone_number_id` returns `200 OK` and logs IDs only.
- Only `/webhooks/whatsapp` is exempted from CSRF (`PreventRequestForgery`). Ingress is protected by `LimitBody::bytes(256 * 1024)` and `throttle_whatsapp_webhook`. Tokens, phone numbers, and message bodies are never logged.
- `ProcessWhatsappWebhook` orders unprocessed events by `event_timestamp` and updates `window_expires_at = event_timestamp + 24h` monotonically.

### 4. Window, Template, and Opt-In/Opt-Out Rules

- **24h service window:** Free-form `send_text` (AI or staff) is permitted only when `window_expires_at > now` and the thread is not opted out.
- **Templates:** Business-initiated messages outside the 24h window require an approved `pt_BR` template and an active opt-in (`opted_in_at IS NOT NULL` and not opted out).
- **Opt-out:** Inbound messages matching `"SAIR"`, `"PARAR"`, `"STOP"`, `"CANCELAR"`, or `"DESCADASTRAR"` (case-insensitive, trimmed of whitespace/punctuation, accent-insensitive, whole-message match) immediately set `opted_out_at = now`, mirror to `contact_consents`, send a single deterministic confirmation inside the open window, and block all subsequent automated and template sends. The inbox says that the person asked for no more messages; it does not call the window closed. Subsequent messages after opt-out are stored encrypted and flagged to staff (`needs_human_attention` + deduped `Task`) with no reply and no LLM call.

### 5. Identity, AI Assistant Scope, and Fallbacks

- **Identity matching:** Inbound sender phone is normalized via `support::br_phone::normalize_phone` and matched against non-anonymized `contacts` of that `firm_id`. A conversation that is already linked keeps its contact only while the number is theirs (amendment of 2026-12-25). Exactly one match identifies the contact; if more than one contact shares the phone, the sender is treated as unknown (intake flow, no case data) and flagged `potential_duplicate`.
  - **Known contact (with active `portal_accesses` row):** Client flow. Case data is loaded exclusively through `agent_runtime::case_context::load_cases_told_on_whatsapp(firm_id, contact_id)`, which requires an active (`convidado` or `ativo`) `portal_accesses` row and takes only released cases of the level `normal` (`LegalCase::told_on_whatsapp`, amendment below), exposing only ADR 0058 portal-visible fields. Sealed cases, court credentials, finance data, and unapproved AI drafts never reach the LLM.
  - **Unknown sender (or unlinked/ambiguous lead):** Intake flow. Before the first AI exchange, sends a deterministic `pt-BR` privacy notice (controller, third-party AI provider disclosure, `/privacidade` and revocation contact) and records `privacy_acknowledged` with the consent text version only after the sender replies to continue (no LLM call before acknowledgement). Collects name, subject, and urgency across turns and records/updates the lead and interaction via `channel_capture::capture` with `channel = "whatsapp"` (known contacts bypass the 30/hour new-contact cap; over-cap intake is skipped without linking `contact_id`).
- **AI Gate, Flood Limit & Budget:** The assistant enforces an atomic per-phone hourly turn cap (20/hour) before any LLM call, and runs only when `effective_erp_ai_enabled(&gemini, Some(&firm))` is true and the firm's monthly token budget (ADR 0055) is not exhausted (`agent_routing::select(&RoutingPurpose::Outro, ...)` with `is_read_only: false`). Every LLM call is recorded in `ai_usage_events`.
- **Guardrails & Handover:** The system prompt strictly prohibits legal advice or outcome promises (OAB Provimento 205/2021) and forbids writing any record other than intake lead/interaction via `channel_capture::capture`. When the user requests human assistance, the model signals low confidence / handover, or model output fails structured JSON parsing, `needs_human_attention` is set atomically on the thread and a single deduped `Task` (`area = "crm"`, `status = "todo"`) is created for firm staff; raw non-JSON model output is never sent to a client.
- **Without an assistant (#519):** When the AI gate is off (the default), the hourly turn limit is exceeded, the monthly budget is exhausted, or the LLM provider errors, the inbound message and the lead or interaction are recorded and the conversation is marked as waiting (`needs_human_attention`, shown as "Aguarda resposta"). The client gets **one** fixed answer per conversation window: the message arrived and a person of the firm will answer, plus the firm's privacy channel for requests about personal data. The answer is stored as `sender_kind = 'system'`, `message_type = 'fallback'`. A new window starts with the first message after the 24 hours closed; a staff reply also counts as the answer of the window. No LLM is called.
  - A `Task` is created only for the hourly limit and for provider errors. With the AI off or out of budget every conversation waits, so a task per conversation would repeat the inbox.
  - Over the daily cap of new contacts the conversation is still marked as waiting, with no notice and no answer.
  - An assistant reply that comes back empty is replaced by the same fixed answer and marks the conversation too.
- **Notice to the inbox (#519):** When a conversation starts to wait (including a handover and a message after an opt-out), active members with `whatsapp.gerir` get an in-app notification of kind `whatsapp_waiting` (and e-mail if their delivery mode says so). Title, body and link carry no name, number or message text. Category `InboxMessage` has no preference switch.

### 6. Staff UI, RBAC, and LGPD Retention

- **ADM Settings (`/adm/whatsapp`):** Protected by `FirmPolicy::manage_site_identity`. Allows configuring `waba_id`, `phone_number_id`, `display_phone_number`, `access_token`, and `verify_token` with optimistic `revision` guard and `activity_log` (IDs/settings only).
- **CRM Inbox (`/erp/crm/whatsapp`):** Protected by `whatsapp.gerir` (`WhatsappPolicy::manage`, seeded for `Administrator` and `AutonomousLawyer`? Seeded for `Administrator` by default per issue #61). Displays threads and messages with `encrypt_history(true)` and `Cache-Control: private, no-store`, and allows manual staff replies inside the 24h window (recording `sender_user_id` and `created_at`).
- **Retention, Erasure, Export, and Key Rotation:**
  - `sealed:rotate-keys` re-wraps all encrypted fields in `whatsapp_connections`, `whatsapp_webhook_events`, `whatsapp_threads`, and `whatsapp_messages`, and unconditionally recomputes `phone_hash` for all non-erased threads and non-null webhook events under the current `APP_KEY`. `whatsapp:recompute-phone-hashes` idempotently backfills existing rows after deploy (#228).
  - `SweepWhatsapp` (`whatsapp.sweep`) daily deletes processed `whatsapp_webhook_events` older than 30 days and `whatsapp_messages` / inactive `whatsapp_threads` older than 24 months.
  - `crm_retention::erase_contact` calls `whatsapp::retention::scrub_for_contact`, deleting or anonymizing threads, messages, and webhook payloads for the erased/anonymized contact.
  - `whatsapp::retention::export_for_contact` is available as a service function only (no HTTP export endpoint yet; tracked in #76).
  - Sealing a case (`LegalCase::write_text`) disables portal visibility (`portal_enabled = false`), immediately preventing the WhatsApp assistant from seeing that case.

## Consequences

- `src/services/agents/` stays at 2 files and data-agnostic; `tests/sealed_cases.rs` and `tests/llm_path_guard.rs` remain untouched.
- All WhatsApp credentials, phone numbers, and message bodies are encrypted at rest and excluded from logs.
- #64 (multichannel capture unification) can reuse `whatsapp_webhook_events`, `whatsapp_threads`, and `whatsapp_messages`.

## Amendment (2026-12-25, #519): only cases of the level `normal`

**Decision of the owner.** A case of the level `confidencial` or above gives the assistant nothing: no title, number, status, movement, deadline, hearing, document request, explanation or count, neither in the prompt nor in an answer. The portal does not change: there the client still reads it.

**One rule**, in `src/models/legal_case/portal.rs`: `LegalCase::told_on_whatsapp` (query) and `may_be_told_on_whatsapp` (loaded case) are the release of ADR 0058 **and** the level `normal`. It names the level that may leave, so a new level stays out until somebody decides otherwise.

**What the client reads.** New cases are `confidencial` by default, so this is the normal case. When the client can open such a case in the portal, a fixed text (`assistant/kept_apart.rs`) says that not everything can be handled on WhatsApp, gives the address of the portal login and the office as the way, and offers a person. It never says which cases, nor how many.

- The model is **not** told. Its prompt is byte for byte the one of a client without such cases.
- With `normal` cases too, the model's answer about those goes out, followed by the fixed text.
- Without any `normal` case the model's answer is dropped, because it would say that the client has no case. Only its judgement whether a person is needed is used, as before. The message `ATENDENTE`, which the text offers, calls a person whatever the model says.
- A client whose cases are not released, are in secrecy, or who has no access to the portal gets the answers of before: the text would give away that a case exists.

**One wording for everybody.** Without the hidden cases the list in the prompt is incomplete, and the model may not know that. So every prompt, also that of a client without a case, says that the list may be incomplete and forbids a total and any statement that there is no other case, hearing, deadline, movement or document request. For such questions the model points to the portal or to a person.

**What changes while the model writes.** Right before the send, after the capture, the task and the notices, the told cases are read again with all their items. If anything differs (the level, a withdrawn or edited item, the client of the case, the number of the contact), the answer is dropped and the fixed text goes out (when nothing is kept apart: the usual text that a person will answer). What the model was given before the change cannot be taken back. A known client's prompt holds the system text and the message of that moment only: no earlier answer comes back, because none is kept for the model. The conversation itself stays in the inbox of the firm.

**Everything that writes on WhatsApp by itself, or by one click:**

| Path | Content | Case of the level `confidencial` |
| --- | --- | --- |
| Assistant, known client (`assistant/inbound.rs`) | released items of the cases, through the model | **changed:** nothing, fixed text |
| Assistant, unknown sender (`intake`) | what the sender wrote; never case data | unchanged |
| Privacy notice, fixed answer without an assistant, confirmation of `SAIR` | fixed texts | unchanged |
| Explanation of an act (`case_act_explanations/workflow.rs`, on approval) | the approved text, or the template `atualizacao_portal` with a fixed subject | already refused (ADR 0082); now reads the same rule |
| Collection reminder (`finance_collection/delivery/whatsapp.rs`) | template with the due date of the invoice; no case | unchanged |
| Document requests, portal invitation | by e-mail, never by WhatsApp; the text names no case | unchanged |
| Follow-ups, deadline and hearing reminders | inside ActaZ and by e-mail to the team | unchanged |
| Reply or template sent from the inbox (`retention.rs`) | what a member of the firm types | unchanged: not automatic |

### The number must still be the contact's

A conversation keeps its contact, but a number can get another owner. The linked contact counts for everything sent automatically only while the number is theirs (`src/services/whatsapp/sender.rs`):

- **It is the phone of the contact now,** compared as for the collection reminders: with and without the ninth digit is the same number.
- **Or staff confirmed it by merging.** There is no button that links a conversation to a contact. The merge of two contacts is that choice: the lead of a client's second number becomes the client. `crm.contact.merged` in the activity log names the conversations (`confirmed_whatsapp_threads`). The confirmation ends when the phone of the contact changes afterwards (`contact.updated` with the field `phone`, also written by an LGPD correction), or when the number is the phone of another contact. No migration, and no personal data in the log. Merges from before this rule name no conversation: such a number is unknown until staff type it as the phone.

Otherwise the sender is unknown: privacy notice, intake, no case, no portal note, no explanation of an act. The first message notes `whatsapp.thread.number_left` once, makes the conversation wait for a person, and drops what the old contact had told the assistant (name, subject, the yes to the privacy notice). The inbox says so above the conversation while it is true. The conversation and its history stay at the old contact for staff; the new messages belong to the new lead, also in the LGPD copy.

Limits: the conversation stays linked to the old contact, and nobody can link it to another one. A new owner who is a client of the firm therefore stays unknown to the assistant there, even with the number in their record; a person answers them. Moving the link would also move the old history to them, so this needs a decision. An opt-out counts for the conversation, so `SAIR` of the new owner also stops the reminders to the old contact until a new opt-in: too few messages, never too many. Erasing the old contact erases the whole conversation. Erasing the new person removes their messages, their name, what they told the assistant and the raw events, and keeps the messages of the old contact. The retention jobs delete none of the three log entries that this rule reads.
