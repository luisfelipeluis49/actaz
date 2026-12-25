# ADR 0057: WhatsApp Cloud API Onboarding, Compliance, and Webhook Architecture

- **Status:** Accepted (owner decisions 2026-12-06; see "Owner decisions")
- **Date:** 2026-12-06
- **Issue:** [#12](https://github.com/luisfelipeluis49/actaz/issues/12)
- **Related:** [ADR 0021](0021-crm-intake-and-consent.md) (CRM intake and consent), [ADR 0030](0030-crm-retention-and-erasure.md) (CRM retention and erasure), [ADR 0040](0040-finance-cash-flow-and-collection.md) (Collection outbox), [ADR 0042](0042-boleto-pix-charges.md) (Encrypted firm provider connections and callback inbox), [ADR 0046](0046-llm-provider-and-crates.md) (LLM provider and LGPD transfer gate), [ADR 0048](0048-agent-runtime.md) (Agent runtime), [ADR 0055](0055-automatic-model-routing.md) (Automatic model routing), [#61](https://github.com/luisfelipeluis49/actaz/issues/61) (WhatsApp AI assistant), [#64](https://github.com/luisfelipeluis49/actaz/issues/64) (Multichannel capture)

## Context

ActaZ's WhatsApp AI assistant ([#61](https://github.com/luisfelipeluis49/actaz/issues/61)) and multichannel capture ([#64](https://github.com/luisfelipeluis49/actaz/issues/64)) require integrating with Meta's **WhatsApp Business Platform (Cloud API)**. Because ActaZ is multi-tenant, each law firm (*escritório*) may operate its own WhatsApp Business Account (WABA) and business phone number.

### Existing Codebase State and Gap Analysis

A search of the repository on 2026-12-06 shows only an M0 skeleton and configuration placeholders:

| Area | What Exists Today | Gap vs. #61 / #64 Requirements |
| --- | --- | --- |
| Service trait & fake | `src/services/whatsapp/mod.rs` defines `OutboundWhatsappMessage` (`to_phone`, `body`), `WhatsappClient` (`send_text`, `verify_webhook_token`), and `FakeWhatsappClient` (in-memory `Arc<Mutex<Vec<...>>>`), exercised in `tests/tenancy_and_rbac/`. | No `MetaWhatsappClient` HTTP implementation over `reqwest`; no template-message (`send_template`), media upload/download, or error-code mapping; no 24-hour window tracking. |
| Environment config | `.env.example` (lines 99–102) lists `WHATSAPP_PROVIDER=fake`, `WHATSAPP_PHONE_NUMBER_ID=`, `WHATSAPP_ACCESS_TOKEN=`, `WHATSAPP_VERIFY_TOKEN=`. | No typed config struct reads these variables; single-tenant env vars cannot represent per-firm WABAs/tokens in multi-tenant production. Missing `WHATSAPP_APP_SECRET` for webhook HMAC validation. |
| Firm model | `src/models/firm.rs` has `Firm.whatsapp_number: Option<String>` for public `wa.me` links on the institutional website. | No `whatsapp_connections` table for `waba_id`, `phone_number_id`, encrypted `access_token`, `verify_token`, or rotation via `sealed:rotate-keys`. |
| Webhooks & routes | None. No WhatsApp handler or route exists under `src/http/handlers/` or `src/routes/`. | Missing `GET` webhook challenge verification, `POST` raw-body `X-Hub-Signature-256` HMAC validation, idempotent webhook inbox, and async queue worker. |
| CRM & Finance hooks | `src/services/crm_reports.rs` lists `"whatsapp"` in `CHANNELS`; `src/services/finance.rs` and `src/services/finance_collection.rs` write `"whatsapp"` rows to `collection_outbox` (`TODO(M7)`). | No inbound lead/contact capture pipeline, no outbound template dispatch, and no opt-in/opt-out enforcement for WhatsApp. |

## Onboarding Checklist (Meta Business Platform)

All external claims below were researched on **2026-12-06**. Items whose exact live figures, regional SLAs, or recent Meta UI/policy changes could not be directly verified from a primary Meta page are marked **unverified**.

### 1. Meta Business Portfolio and Brazilian Law Firm Verification

1. **Meta Business Portfolio:** Create or select a Meta Business Portfolio (`business.facebook.com`) with 2FA enabled for all portfolio admins ([Meta Cloud API Get Started](https://developers.facebook.com/docs/whatsapp/cloud-api/get-started), accessed 2026-12-06).
2. **Exact-Match Business Info:** Populate *Informações da Empresa* (Legal Name / *Razão Social*, CNPJ, physical address, commercial phone, and HTTPS website) matching Receita Federal records. Meta expects the firm's public website to display its legal name and CNPJ clearly (e.g., footer/contact page) ([Meta Business Help Center — Business Verification](https://www.facebook.com/business/help), accessed 2026-12-06).
3. **Accepted Brazilian Documents (CNPJ):** If automated registry checks do not verify the firm automatically, Meta accepts:
   - *Comprovante de Inscrição e de Situação Cadastral* (Cartão CNPJ);
   - *Contrato Social* or *Estatuto Social* registered with the competent board/registry (or *CCMEI* / *Requerimento de Empresário* where applicable);
   - Secondary address/phone proof if requested (recent utility bill or corporate bank statement showing legal name and address).
4. **Domain/Contact Confirmation & Timeline:** Confirm ownership via corporate email, phone/SMS, or domain verification. Meta documentation cites up to **14 working days** for manual Business Verification review (automated checks can complete faster; exact current SLA for Brazilian *sociedades de advogados* / OAB-registered entities is **unverified**).

### 2. WABA, Phone Number Registration, Display Name, and 2FA PIN

1. **WABA & Number Addition:** Link a WhatsApp Business Account (WABA) to the Meta App (`WhatsApp > API Setup` or WhatsApp Manager) and add a business phone number verified via SMS or voice OTP ([Meta Cloud API Get Started](https://developers.facebook.com/docs/whatsapp/cloud-api/get-started), accessed 2026-12-06).
2. **Phone Number Registration & 2FA PIN:** Activate the number on the Cloud API via `POST https://graph.facebook.com/{version}/{phone_number_id}/register` with a 6-digit Two-Step Verification PIN (`{"pin": "6_DIGIT_PIN"}`) ([Meta Cloud API Phone Numbers — Registration](https://developers.facebook.com/docs/whatsapp/cloud-api/reference/phone-numbers), accessed 2026-12-06). Note: Meta has been rolling out changes to 6-digit PIN requirements for certain eligible Cloud API numbers; verify current behavior in App Dashboard at onboarding time.
3. **Display Name Approval:** Submit the firm's display name following Meta's Display Name Guidelines and monitor `name_status` (`APPROVED`, `DECLINED`, `AVAILABLE_WITHOUT_REVIEW`) and `verified_name` via WhatsApp Manager or Graph API ([Meta Cloud API Phone Numbers](https://developers.facebook.com/docs/whatsapp/cloud-api/reference/phone-numbers), accessed 2026-12-06). Typical review is 24–48 hours (exact current SLA **unverified**). Recipients who have not saved the number may still see the raw phone number briefly until registration propagates.

### 3. Migrating an Existing Number (Full Cutover vs. Coexistence)

- **Standard Migration (Full Cutover):** Registering a number already active on the mobile WhatsApp or WhatsApp Business App directly in WhatsApp Manager fails with *"Phone Number In Use"*. The firm must back up chats and delete the account inside the mobile app (`Settings > Account > Delete my account`) before registering it on the Cloud API; mobile chat history is **not** transferred ([Meta Cloud API — Migrate Phone Number](https://developers.facebook.com/docs/whatsapp/cloud-api/get-started/migrate-existing-whatsapp-number-to-a-business-account), accessed 2026-12-06).
- **WhatsApp Business App Coexistence:** Allows keeping the mobile WhatsApp Business App active alongside the Cloud API (syncing via `history`, `smb_app_state_sync`, and `smb_message_echoes` webhooks), **but is only available through Tech Provider / Solution Partner Embedded Signup** (`whatsapp_business_app_onboarding`), not via self-serve manual Cloud API setup ([Meta Embedded Signup — Onboard WhatsApp Business App Users](https://developers.facebook.com/docs/whatsapp/embedded-signup/custom-flows/onboarding-business-app-users), accessed 2026-12-06).

### 4. System User Access Tokens and Lifetime

- **Temporary Tokens (24 hours):** The token shown in `WhatsApp > API Setup` expires in **24 hours** and must never be used in production ([Meta Cloud API Get Started](https://developers.facebook.com/docs/whatsapp/cloud-api/get-started), accessed 2026-12-06).
- **System User Access Tokens (Non-expiring):** In Meta Business Settings (`Users > System Users`), create an Admin System User, assign the Meta App and WABA (Full Control), and generate a token set to **Never** expire with permissions:
  - `whatsapp_business_messaging`
  - `whatsapp_business_management`
  - `business_management`
  ([Meta System Users](https://developers.facebook.com/docs/marketing-api/system-users), accessed 2026-12-06).
  A System User token still becomes invalid if manually revoked, if the System User or its asset assignments are removed, or if Meta triggers a security reset.

### 5. Manual BYO-WABA vs. Embedded Signup (Tech Provider / Solution Partner)

| Dimension | Option A: Manual BYO-WABA (Recommended Phase 1) | Option B: Embedded Signup (Phase 2) |
| --- | --- | --- |
| **Firm onboarding UX** | Firm admin creates/verifies its own Meta Business Portfolio & WABA, generates a System User token, and saves `waba_id`, `phone_number_id`, and token in ActaZ ADM. | Firm clicks *"Conectar WhatsApp"* popup inside ActaZ (Facebook Login for Business + JS SDK) and grants access in-flow. |
| **What ActaZ must become** | Standard Meta App operator (no Tech Provider / Solution Partner status needed if firms connect to ActaZ's app or their own). | **Tech Provider** (clients pay Meta directly) or **Solution Partner** (partner credit line / consolidated billing) ([Meta Tech Providers](https://developers.facebook.com/docs/whatsapp/solution-providers/get-started-for-tech-providers), accessed 2026-12-06). |
| **Meta prerequisites** | Verified firm Business Portfolio for scaling; standard webhook/token setup. | ActaZ must complete its own Business Verification, Tech Provider onboarding, **Meta App Review** for `whatsapp_business_management` & `whatsapp_business_messaging`, Configuration ID, session logging, and server-side `GET /oauth/access_token` exchange ([Meta Embedded Signup](https://developers.facebook.com/docs/whatsapp/embedded-signup), accessed 2026-12-06). |
| **Business App Coexistence** | Not supported. | Supported (`whatsapp_business_app_onboarding`). |

## Template, Messaging, Policy, and Pricing Constraints

### 1. 24-Hour Customer Service Window and Template Categories

- **24-Hour Window:** An inbound message from a user opens (or resets) a **24-hour customer service window**, during which the firm may send free-form **Service** messages (text, media, interactive) without template pre-approval. Outside this window, only Meta-approved **Message Templates** may be sent ([Meta Cloud API Messaging](https://developers.facebook.com/docs/whatsapp/cloud-api/guides/send-messages), accessed 2026-12-06).
- **Template Categories** ([Meta Message Templates Guidelines](https://developers.facebook.com/docs/whatsapp/message-templates/guidelines), accessed 2026-12-06):
  - **Utility:** Non-promotional, transaction/request-specific updates (e.g., consultation confirmations, case-status notifications, invoice/receipt notices). Adding promotional text causes Meta to reclassify the template as **Marketing**.
  - **Authentication:** Strict preset OTP/verification templates; **no URLs, media, or emojis** allowed; requires copy-code or one-tap buttons.
  - **Marketing:** Promotional, awareness, newsletters, or mixed utility+promotional content.
  - **Service (non-template):** Free-form replies inside an open 24-hour window.

### 2. Approval, `pt_BR` Specifics, Quality Rating, and Messaging Limits

- **Approval & Typical Rejections:** Templates must specify language (`pt_BR` for Brazilian Portuguese). Common rejection reasons: variable-only bodies (`{{1}}`), vague/generic text, mismatched category (marketing copy labeled `Utility`), missing sample values during submission, or policy-violating content. Low user feedback can transition a template to **Paused** or **Disabled**.
- **Opt-In:** Meta's Messaging Policy requires **explicit, active user opt-in** before sending business-initiated messages, plus immediate honoring of opt-out requests ([Meta Business Messaging Policy](https://business.whatsapp.com/policy), accessed 2026-12-06).
- **Quality Rating & Messaging Limits:** Quality is tracked as **High (Green)**, **Medium (Yellow)**, or **Low (Red)**. Messaging limits apply at the **Business Portfolio** level across all numbers for business-initiated conversations/templates in a rolling 24-hour window (replies inside the 24h window do not count toward the limit) ([Meta Messaging Limits](https://developers.facebook.com/docs/whatsapp/messaging-limits), accessed 2026-12-06):
  - **250** unique users/24h (starting tier for new portfolios);
  - **2,000** -> **10,000** -> **100,000** -> **Unlimited** via Business Verification / partner verification and automatic scaling (requires Connected status, Medium/High quality, and >=50% utilization over 7 days; exact threshold details for the 250->2,000 transition should be re-checked in WhatsApp Manager at launch).

### 3. Pricing Model (Brazil / BRL)

Meta moved from 24-hour conversation bundles to **per-message delivered** pricing by category (`Marketing`, `Utility`, `Authentication`, `Service`), with native **BRL** billing supported for `+55` Brazil numbers, a monthly free allowance for Service messages, and a **72-hour free window** for conversations initiated via Click-to-WhatsApp ads ([Meta WhatsApp Pricing](https://developers.facebook.com/docs/whatsapp/pricing), accessed 2026-12-06).

> **Unverified Pricing Figures:** Third-party summaries cite Brazil list rates around `R$ 0.3217` (Marketing) and `R$ 0.035` (Utility / Authentication / Service) with 1,000 free Service messages/month per number, but these exact BRL unit prices and volume-tier breakpoints could not be directly verified against Meta's live rate card PDF/page during this spike and are marked **unverified**. Confirm current BRL rates on `developers.facebook.com/docs/whatsapp/pricing` before enabling billing estimates.

### 4. Supported Media Types and Size Limits

Per [Meta Cloud API Media](https://developers.facebook.com/docs/whatsapp/cloud-api/reference/media) (accessed 2026-12-06):

| Media Kind | Supported Formats / Codecs | Max Size |
| --- | --- | --- |
| **Image** | JPEG (`image/jpeg`), PNG (`image/png`), 8-bit RGB/RGBA | **5 MB** |
| **Document** | PDF, DOC/DOCX, XLS/XLSX, PPT/PPTX, TXT | **100 MB** |
| **Audio** | AAC, AMR, MP3, M4A, OGG (Opus codec only, mono) | **16 MB** |
| **Video** | MP4, 3GPP (H.264 video + AAC audio, single audio stream) | **16 MB** |
| **Sticker** | WebP (`image/webp`) | **100 KB** (static) / **500 KB** (animated) |

### 5. Regulated Professions & Legal Services Policy

- **Meta Policy:** Legal services are **not** on Meta's prohibited goods/verticals list, so law firms may use WhatsApp Cloud API for client support, intake, scheduling, and case updates. However, **debt collection** and **bail bonds** are restricted/prohibited under Meta's Business Messaging Policy ([Meta Business Messaging Policy](https://business.whatsapp.com/policy), accessed 2026-12-06). This directly affects ActaZ's `collection_outbox` (`ADR 0040`): WhatsApp billing notices must be framed as neutral `Utility` invoice/due-date reminders with prior opt-in, avoiding aggressive debt-collection/dunning language.
- **OAB / EOAB Ethics:** Independent of Meta, Brazilian lawyers remain bound by Law 8.906/1994 (EOAB) and OAB Provimento 205/2021: no mass cold solicitation, no outcome guarantees, and strict preservation of attorney-client confidentiality.

## Webhook Security and LGPD Plan

Following ActaZ's existing provider-connection and callback-inbox patterns ([ADR 0042](0042-boleto-pix-charges.md)):

1. **GET Verification (`GET /webhooks/whatsapp`):** Validate `hub.mode == "subscribe"` and compare `hub.verify_token` in constant time against the configured verification token; return `hub.challenge` as `text/plain` `200 OK` (or `403` on mismatch).
2. **POST Signature Validation (`X-Hub-Signature-256`):** Read the **raw request bytes** before any JSON deserialization, compute `HMAC-SHA256(app_secret, raw_body)`, and compare in constant time against `sha256=<hex>` in `X-Hub-Signature-256` ([Meta Webhooks Security](https://developers.facebook.com/docs/graph-api/webhooks/getting-started#verification-requests), accessed 2026-12-06). Reject missing/invalid signatures with `401`/`403`.
3. **Replay, Idempotency, Retries, and Ordering:**
   - Meta retries failed/timed-out webhooks with exponential backoff for **up to 7 days** and does **not** guarantee chronological ordering ([Meta Webhooks](https://developers.facebook.com/docs/whatsapp/cloud-api/webhooks), accessed 2026-12-06).
   - Persist inbound payloads in an idempotent `whatsapp_webhook_events` inbox keyed by `(firm_id, external_event_id / wamid)`, enqueue an async job, and return `200 OK` immediately. Order conversation state by the payload's message timestamp, not arrival time.
4. **Rate Limiting & Outbound Throttling:** Apply ingress burst rate limiting on `/webhooks/whatsapp`. On outbound sends, handle Meta `130429` (throughput rate limit) and pair rate limits with queue backoff; default Cloud API throughput starts around 20 messages/second and scales automatically with quality and volume (exact starting/max MPS for current tiers **unverified**).
5. **Tenant Routing:** Route `POST` events by `entry[].changes[].value.metadata.phone_number_id` (and `entry[].id` WABA ID) via an indexed lookup on `whatsapp_connections`. If `phone_number_id` is unknown/disconnected, return `200 OK` (preventing 7-day retry storms) and log an IDs-only warning.
6. **Secret Storage & Key Rotation:** Store per-firm `access_token`, `verify_token`, and optional per-firm `app_secret` encrypted at rest using `laravel::crypt::Encrypted<String>` (AES-256-GCM under `APP_KEY`) and wire `whatsapp_connections` into `sealed:rotate-keys` (`src/console/sealed_keys.rs`). Never log tokens, secrets, phone numbers, or message text.
7. **Failure Handling When AI Gate Is Off:** If the firm has not enabled AI, lacks the `ADR 0046` Paid Services + ANPD transfer confirmation, or exceeds its `ADR 0055` monthly token budget, **still** record the inbound message as a CRM lead/interaction (#64) and reply with a deterministic `pt-BR` fallback directing the user to the firm's human contact channel—never calling an LLM.
8. **LGPD Controls:**
   - Record explicit opt-in / consent (`ADR 0021`) before sending business-initiated templates.
   - **Sealed-case & credential boundary (`AGENTS.md` §5):** `is_sealed = true` cases and court credentials MUST NEVER be sent to any LLM, included in WhatsApp AI context, or transmitted in WhatsApp messages.
   - **Retention & Data-Subject Rights (`ADR 0030`):** Encrypt stored WhatsApp message bodies at rest, enforce firm-configured retention periods, and support LGPD Art. 18 export and erasure/anonymization.

## Cost, Operations, and Local Development

- **Costs per Firm:** Under Phase 1 (BYO-WABA), Meta bills per-message fees directly to each firm's Meta Business Portfolio payment method; ActaZ's variable cost is Gemini token usage bounded by `ADR 0055` firm monthly budgets.
- **Test Number & Sandbox:** Meta App Dashboard (`WhatsApp > API Setup`) provides a free Meta-managed `+1 555...` test number, a 24-hour temporary token, and verified test recipient numbers (free for development; exact max test-recipient count **unverified**).
- **Local Development:** Expose local HTTPS via `ngrok` (or Cloudflare Tunnel) to Meta App Dashboard `WhatsApp > Configuration` for live webhook testing, and use Meta's synthetic webhook *Test* button. Automated `cargo test` suites continue using `FakeWhatsappClient` with zero network calls.

## Recommended Architecture for #61 and #64

1. **Client & Transport (`src/services/whatsapp/`):** Keep `WhatsappClient` and `FakeWhatsappClient`; add `MetaWhatsappClient` over `reqwest` (sensitive `Authorization` header, redirects disabled, injectable transport for tests), plus `send_template` and media download/upload methods.
2. **Persistence:** Add `whatsapp_connections` (firm-scoped, encrypted tokens/secrets, `sealed:rotate-keys`), `whatsapp_webhook_events` (idempotent inbox), and `whatsapp_messages` (encrypted body, `wamid`, direction, `window_expires_at` for 24h tracking).
3. **Async Pipeline:** `GET /webhooks/whatsapp` (verify) + `POST /webhooks/whatsapp` (raw-body `X-Hub-Signature-256` -> `whatsapp_webhook_events` -> enqueue `ProcessWhatsappWebhookJob` -> `200 OK`) -> worker resolves `Firm` & `Contact`, records #64 CRM capture, and invokes #61 AI assistant (or deterministic `pt-BR` fallback when AI gate is off).

## Open Questions for Owner Decision

1. **Phase 1 Onboarding Model:** Confirm starting with **Manual BYO-WABA** in #61/#64 and deferring **Embedded Signup (Tech Provider + Meta App Review)** to a dedicated follow-up milestone.
2. **Meta App Topology:** Should ActaZ operate a **single platform Meta App** (one `WHATSAPP_APP_SECRET` for `X-Hub-Signature-256`, routing tenants by `phone_number_id` with each firm's System User token) or allow each firm to register its own Meta App?
3. **Collection Reminders (#48 / #101):** Confirm restricting WhatsApp collection notices to neutral `Utility` due-date/invoice reminders with explicit opt-in, excluding overdue/dunning copy to stay compliant with Meta's Messaging Policy.
4. **Business App Coexistence:** Confirm whether pilot law firms can use a dedicated Cloud API number initially, or if keeping the mobile WhatsApp Business App on the same number (requiring Tech Provider Embedded Signup) is a launch blocker.

## Owner decisions (2026-12-06)

1. **Onboarding model:** Phase 1 is Manual BYO-WABA. Embedded Signup (Tech Provider + Meta App Review) is deferred to a later milestone.
2. **Meta app topology:** a single ActaZ platform Meta App; one `WHATSAPP_APP_SECRET` validates `X-Hub-Signature-256`, tenants are routed by `phone_number_id` with each firm's own System User token.
3. **Collection reminders (#48 / #101):** WhatsApp is limited to neutral `Utility` due-date/invoice reminders with explicit opt-in; no overdue or dunning wording.
4. **Business App coexistence:** not answered yet. Default until decided: pilot firms use a dedicated Cloud API number; coexistence stays out of Phase 1.

## Consequences

- #61 and #64 have a clear, LGPD-compliant, multi-tenant integration blueprint without blocking on Meta Tech Provider App Review in Phase 1.
- Existing `FakeWhatsappClient` tests remain intact and isolated from network calls.
- Per-firm credentials follow the same `Encrypted<String>` + `sealed:rotate-keys` discipline used across Vault, Finance, and Connectors.

## References

- Meta for Developers — WhatsApp Cloud API Get Started: https://developers.facebook.com/docs/whatsapp/cloud-api/get-started (accessed 2026-12-06)
- Meta for Developers — Phone Numbers & Registration: https://developers.facebook.com/docs/whatsapp/cloud-api/reference/phone-numbers (accessed 2026-12-06)
- Meta for Developers — Migrate Existing WhatsApp Number: https://developers.facebook.com/docs/whatsapp/cloud-api/get-started/migrate-existing-whatsapp-number-to-a-business-account (accessed 2026-12-06)
- Meta for Developers — Embedded Signup & Tech Providers: https://developers.facebook.com/docs/whatsapp/embedded-signup and https://developers.facebook.com/docs/whatsapp/solution-providers/get-started-for-tech-providers (accessed 2026-12-06)
- Meta for Developers — Onboarding WhatsApp Business App Users (Coexistence): https://developers.facebook.com/docs/whatsapp/embedded-signup/custom-flows/onboarding-business-app-users (accessed 2026-12-06)
- Meta for Developers — System Users: https://developers.facebook.com/docs/marketing-api/system-users (accessed 2026-12-06)
- Meta for Developers — Send Messages & 24-Hour Window: https://developers.facebook.com/docs/whatsapp/cloud-api/guides/send-messages (accessed 2026-12-06)
- Meta for Developers — Message Templates Guidelines: https://developers.facebook.com/docs/whatsapp/message-templates/guidelines (accessed 2026-12-06)
- Meta for Developers — Messaging Limits: https://developers.facebook.com/docs/whatsapp/messaging-limits (accessed 2026-12-06)
- Meta for Developers — Pricing: https://developers.facebook.com/docs/whatsapp/pricing (accessed 2026-12-06)
- Meta for Developers — Supported Media Types: https://developers.facebook.com/docs/whatsapp/cloud-api/reference/media (accessed 2026-12-06)
- Meta for Developers — Webhooks & Security (`X-Hub-Signature-256`): https://developers.facebook.com/docs/whatsapp/cloud-api/webhooks and https://developers.facebook.com/docs/graph-api/webhooks/getting-started#verification-requests (accessed 2026-12-06)
- WhatsApp Business Messaging Policy: https://business.whatsapp.com/policy (accessed 2026-12-06)
- Meta Business Help Center — Business Verification: https://www.facebook.com/business/help (accessed 2026-12-06)

## Amendment (2026-12-25, #519): checking the connection, and how a second firm connects

Meta's pages below were read on 2026-12-25. `D/` stands for `https://developers.facebook.com/documentation/`. No call was made to Meta with a token: everything here comes from the documentation, and the first real connection is the first test against Meta.

### What ActaZ does when the data are saved

With `WHATSAPP_PROVIDER=meta`, "Salvar conexão" and "Verificar de novo" do, outside any database transaction and through the guarded client:

1. `GET /debug_token` with the firm's token, to name a missing permission. It only informs: when Meta does not answer it, the other calls decide.
2. `GET /<WABA ID>/phone_numbers` ([D/…/phone-number-management-api](https://developers.facebook.com/documentation/business-messaging/whatsapp/reference/whatsapp-business-account/phone-number-management-api)): the phone number ID must be in this account. The page shows the number and the verified name for the person to compare.
3. `POST /<WABA ID>/subscribed_apps` ([D/…/subscribed-apps-api](https://developers.facebook.com/documentation/business-messaging/whatsapp/reference/whatsapp-business-account/subscribed-apps-api), [D/…/manage-webhooks](https://developers.facebook.com/documentation/business-messaging/whatsapp/solution-providers/manage-webhooks)), with `whatsapp_business_management`.

The data stay when Meta refuses. The page says why, as one of the reasons of `CheckFailure`; Meta's own message is neither kept nor logged. A failure of the network or of Meta does not take down a connection that worked.

**A number belongs to the firm that proved it.** With `meta`, only a connection whose token listed the number (`number_verified_at`) receives webhooks, and only such a connection blocks another firm from saving the same number. Before, a firm could save another firm's number ID and receive or block its messages.

### The steps on the page, and where they come from

| Step | Source |
| --- | --- |
| Add and confirm the number; it must not be in use in the app; adding it does not register it | [D/…/phone-numbers](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-phone-numbers/phone-numbers) |
| System user with the app, the WhatsApp account **and** the Messaging account; token and permissions | [D/…/get-started](https://developers.facebook.com/documentation/business-messaging/whatsapp/get-started), [D/…/access-tokens](https://developers.facebook.com/documentation/business-messaging/whatsapp/access-tokens) |
| Register the number, only by API: a step of the page, after the data are saved | [D/…/registration](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-phone-numbers/registration) |
| Callback address, verify token, field `messages` | [D/…/create-webhook-endpoint](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/create-webhook-endpoint) |
| App in Live mode | [D/…/webhooks/overview](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/overview), [D/…/app-modes](https://developers.facebook.com/documentation/development/build-and-test/app-modes) |
| Payment method | [D/…/pricing](https://developers.facebook.com/documentation/business-messaging/whatsapp/pricing) |
| Test number: comes registered; recipients are added in API Setup (error `131030`); the token of API Setup is temporary | [D/…/phone-numbers](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-phone-numbers/phone-numbers), [D/…/get-started](https://developers.facebook.com/documentation/business-messaging/whatsapp/get-started), [D/…/error-codes](https://developers.facebook.com/documentation/business-messaging/whatsapp/support/error-codes) |
| A registered number stops working in the WhatsApp app | [D/…/phone-numbers](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-phone-numbers/phone-numbers) |

**Registration** is a step of the page since later the same day: see the amendment below. A test number comes registered.

### Graph API v25.0

The default moved from v21.0 (until 2027-01-21) to v25.0 (until 2028-07-29, [Graph API changelog](https://developers.facebook.com/documentation/development/graph-api/changelog)). Checked in the changelogs of v22 to v25 and in the [WhatsApp changelog](https://developers.facebook.com/documentation/business-messaging/whatsapp/changelog) (newest entry served: 2026-05-12), for the calls ActaZ makes (send text and template, media download, webhook fields, permissions):

- v22: nothing about WhatsApp. v23 and v24 point to the WhatsApp changelog. v24 drops certificate transparency. v25 changes the certificate authority of webhook mTLS, which ActaZ does not use (it verifies the signature of the body).
- From v23, template parameter errors have the code `132018`. From v24, status webhooks have no `conversation` object and messaging limits have new fields. ActaZ reads none of them.
- Incoming media webhooks now carry a `url`; media IDs of webhooks work for 7 days.
- No change of the two permissions.

The dates are also in `deploy/server/check-env.sh`, which warns from 60 days before the end ([docs/deploy.md](../deploy.md), "WhatsApp").

### Changes at Meta that ActaZ does not handle yet

- **Users with a username** ([D/…/business-scoped-user-ids](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-scoped-user-ids)): a webhook may carry only a business-scoped user ID, without the phone number. ActaZ cannot record such a message. The page says when one arrived. Replying needs the `recipient` field. It is not confirmed whether usernames are already offered in Brazil.
- **Account model** ([D/…/account-model-evolution](https://developers.facebook.com/documentation/business-messaging/whatsapp/account-model-evolution/onboarding)): the saved `waba_id` is the Messaging account ID. From H1 2028, calls that name a phone number ID must use the WhatsApp account ID. Plan it in 2027.

### How a second firm connects to the one ActaZ app

**Correction.** Option A of section 5 says that no Tech Provider status is needed "if firms connect to ActaZ's app". That is wrong. An app that reaches WhatsApp accounts that its own business does not own needs **Advanced access** through App Review; without it the calls fail with error `200` ([D/…/permissions](https://developers.facebook.com/documentation/business-messaging/whatsapp/permissions)). Without review, only a firm in the same business portfolio as the app can connect.

| | A. Firm shares its accounts with ActaZ's portfolio | B. Embedded Signup, ActaZ as Tech Provider | C. Each firm its own app |
| --- | --- | --- | --- |
| Requirements | ActaZ: verified business, App Review (Advanced access for both permissions). Firm: assigns its WhatsApp account and its Messaging account to ActaZ's portfolio ID; the partner must be business-verified | ActaZ: verified business, App Review, Facebook Login for Business. Firm: completes Meta's flow and adds its payment method | Firm: own developer account, business, app, published. No review for a direct developer |
| Review and time | Review: about 24 hours on average. Business Verification: not confirmed (section 1 cites up to 14 working days) | The same | None for review |
| Meta cost | Messages billed by Meta to the account's payment method; who pays in a shared Messaging account is **not confirmed** | Messages billed to the firm; no credit line | Messages billed to the firm |
| ActaZ builds | Little: a system user token of ActaZ instead of the firm's (a change of the page and of what a firm proves), registration | Most: the signup button or the hosted page, the `account_update` webhook, token exchange, registration, subscription | App Secret and verify token per firm, a signature check per firm |
| Firm's work | Manual steps in Business Suite | A few screens | All of today's steps, plus creating and publishing an app |
| Problems | ActaZ's one token reaches every firm's account: a larger loss if it leaks. Meta describes the sharing and asks for Advanced access of the partner's app; that a software vendor may rely on it without Tech Provider onboarding is **not confirmed** | New accounts are limited to 10 in 7 days, and to 200 after verification and review | Reverses the owner's decision of one app. Whether Meta accepts it for a software vendor's customers is **not confirmed** |

Sources: [D/…/whatsapp-business-accounts](https://developers.facebook.com/documentation/business-messaging/whatsapp/whatsapp-business-accounts) (sharing), [D/…/get-started-for-tech-providers](https://developers.facebook.com/documentation/business-messaging/whatsapp/solution-providers/get-started-for-tech-providers), [D/…/app-review](https://developers.facebook.com/documentation/business-messaging/whatsapp/solution-providers/app-review), [D/…/embedded-signup](https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/overview), [D/…/hosted-es](https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/hosted-es), [D/…/onboarding-customers-as-a-tech-provider](https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/onboarding-customers-as-a-tech-provider). No page read names a fee for verification or review; that there is none is **not confirmed**.

**Recommendation: B, started before the second firm is promised.** It is the way Meta describes for software that serves other businesses, each firm keeps its own token and pays Meta itself, and A needs the same verification and review and ends with one token for every firm. Order: (1) verify ActaZ's business portfolio; (2) with the first firm connected, record the two videos and ask for Advanced access; (3) with access granted, a second firm can already connect with today's manual steps and a token of a system user **of its own portfolio**, once it can add ActaZ's app there (how an app is shared with another portfolio is **not confirmed**, so try it before building); (4) build Hosted Embedded Signup. This needs the owner's decision, because it changes decision 1 (Embedded Signup was deferred).

## Amendment (2026-12-25, #519): ActaZ registers the number

The owner decided that ActaZ makes the call itself. When the check says `number_not_registered`, `/adm/whatsapp` asks for a PIN of 6 digits, warns, asks for a confirmation and sends `POST /<Phone number ID>/register` once. Everything below was read in Meta's documentation on 2026-12-25; no call was made to Meta.

**The request** ([D/…/registration](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-phone-numbers/registration), updated 2026-10-27): `{"messaging_product": "whatsapp", "pin": "<6 digits>"}` with the firm's token. When two-step verification is already on, the PIN must be the existing one; otherwise it becomes the PIN of the number. Meta answers `{"success": true}` ([D/…/registering-phone-numbers](https://developers.facebook.com/documentation/business-messaging/whatsapp/solution-providers/registering-phone-numbers)); any other `2xx` counts as unconfirmed.

**The PIN is kept nowhere.** It arrives as `Password` (no debug output, no old input; `pin` is also in `DONT_FLASH`), becomes a type without `Debug` or `Serialize`, and is written into the body of that one request. The database, the log, the audit entry (`whatsapp.number.registration` with one word for the result), the error texts and the props never hold it. Meta's own words are dropped too, because they could repeat it. The person sees the digits while typing, since nobody can read them later.

**Who and when.** Only `FirmPolicy::manage_site_identity`, and only while the saved reason is `number_not_registered` and the revision is the one on the screen: otherwise the PIN could go to a number that another tab has saved. A lock lets one request of a firm run at a time. A second click or a retry on a registered number sends nothing. Without a token that can be read nothing is sent either, and the page asks for the token again. The route may take 60 seconds instead of the usual 30, so that a slow answer of Meta does not end it between the registration and the check.

**Afterwards** the check of the connection runs by itself. If Meta accepted the registration but still shows the number as `PENDING`, the reason is `registration_pending` and the page says to check again later. A later check that still sees `PENDING` gives `number_not_registered` and the field again, so that a lost registration is no dead end; the field says to use the same PIN. After a timeout or a failure of Meta the outcome is unknown: ActaZ looks the number up, and if it is not connected, the page says to use the same PIN again. After a clear refusal nothing is asked again.

| Answer of Meta ([D/…/error-codes](https://developers.facebook.com/documentation/business-messaging/whatsapp/support/error-codes), updated 2026-12-18) | What the page says |
| --- | --- |
| `133005` wrong PIN | use the existing PIN, or change it in the WhatsApp Manager ([D/…/two-step-verification](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-phone-numbers/two-step-verification)) |
| `131031` account restricted, **or** the PIN does not match | names both causes, because Meta does not say which |
| `133008`, `133009` too many or too fast PIN attempts | how long to wait. Meta says it only in `error_data.details` and does not document the words: ActaZ takes a number followed by a unit of time from it, otherwise it says that Meta gave no time |
| `133016` 10 requests for a number in 72 hours | wait 72 hours |
| `133006` number not verified | where to verify it in the WhatsApp Manager |
| `133015` number deleted recently | wait 5 minutes |
| `133000` an earlier deregistration failed | it has to be repeated first; ActaZ does not make that call |
| `0`, `190` token; `3`, `10`, `200`–`299` permission | save a new token, with the names of the permissions |
| `133004`, `5xx`, no answer in time | unknown outcome, as above |
| no connection | Meta was not reached; the PIN was not sent |
| anything else | not recognised; look in the WhatsApp Manager |

**Already registered.** Meta documents no error code for it: registering again is allowed ([D/…/account-model-evolution](https://developers.facebook.com/documentation/business-messaging/whatsapp/account-model-evolution)). ActaZ therefore guesses none and lets the check decide. `133010` ("not registered") in the check now also gives `number_not_registered`.

**Not confirmed.** (1) That page says that a repeated registration may leave the old PIN in place and that the answer shows it, but not how; ActaZ cannot tell the person. (2) Meta is retiring the PIN for some numbers: it then ignores the value but still wants 6 digits. The page asks for them from everybody and says so. The limit of 10 requests in 72 hours is named before the first one. (3) How soon a registered number stops being `PENDING`.
