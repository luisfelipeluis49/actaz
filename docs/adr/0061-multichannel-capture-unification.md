# ADR 0061: Multichannel Capture Unification

- **Status:** Accepted
- **Date:** 2026-12-06
- **Issue:** [#64](https://github.com/luisfelipeluis49/actaz/issues/64)
- **Related:** [ADR 0021](0021-crm-intake-and-consent.md) (CRM intake & consent), [ADR 0030](0030-crm-retention-and-erasure.md) (CRM retention & erasure), [ADR 0031](0031-crm-contact-deduplication.md) (CRM contact deduplication), [ADR 0057](0057-whatsapp-cloud-api-onboarding.md) (WhatsApp onboarding), [ADR 0058](0058-client-portal.md) (Client portal), [ADR 0060](0060-whatsapp-ai-assistant.md) (WhatsApp AI assistant)

## Context

Leads and contact interactions arrive from five channels already tracked in `crm_reports::CHANNELS`: `manual`, `website_form`, `website_chatbot`, `whatsapp`, and `client_portal`. Previously each channel wrote contacts, interactions, and consents through separate paths without a unified inbox, consistent identity matching, or per-source flood protection.

## Decision

### 1. Single Capture Contract (`src/services/channel_capture/`)

All five channels call `channel_capture::capture(firm_id, channel, sender, payload) -> CaptureOutcome`:
- `CaptureOutcome` returns `{ entry_id, contact_id, interaction_id, created_contact, matched_by, potential_duplicate, duplicate_candidate_ids, consent_state }`.
- `src/services/agents/` remains untouched (2 files); no LLM call is added.
- A capture from the website (`website_form`, `website_chatbot`) notifies the members of the contact's open matter, or those who manage the firm when nobody is responsible (#519). The text is fixed and names nobody; a failure is logged and never loses the lead.

### 2. Identity Matching Order, Verified vs Unverified, & Ambiguity

Matching is strictly scoped to `firm_id` and excludes anonymized contacts (`anonymized_at IS NULL`):
1. **Email** (`normalize_email`)
2. **Normalized Brazilian phone** (`support::br_phone::comparable_phone`: a mobile number with and without the ninth digit is the same, #519)
   A WhatsApp sender comes with a country code: only `55…` is Brazilian ([ADR 0031](0031-crm-contact-deduplication.md)).
3. **Document (CPF/CNPJ)** (11 digits, or 14 digits and letters, compared against `finance_contact_documents.document_encrypted` and the old numbers left in `contacts.tax_document_encrypted`, [ADR 0096](0096-client-registration-and-document.md))
4. **Name-only matching is never performed.**

**Verified vs unverified identities:**
- **Verified identities** (`client_portal` authenticated session, `whatsapp` sender phone as seen by Meta) are permitted to match and attach onto an existing contact (`MatchedBy::ContactId`, `Email`, `Phone`, or `Document`). Matching covers all non-anonymized contacts, clients included.
- **A sender whose contact is already known** (`client_portal`, and a WhatsApp thread with its contact) attaches to that contact (`MatchedBy::ContactId`). The identifiers are not compared again: two people may share an e-mail (#519).
- **`manual` staff entries** prove nothing about the person: the member decides (#519, [ADR 0031](0031-crm-contact-deduplication.md)). With a chosen contact the entry becomes a new matter of that contact; without one it is a new contact, marked as a possible duplicate when the firm knows the e-mail or the phone.
- **Unverified public identities** (`website_form` and `website_chatbot` anonymous visitors, passing `email_verified: false, phone_verified: false`) **never** attach to an existing contact and **never** record consent on an existing contact. Instead, capture creates a **new** contact (reusing only a contact previously created by the exact same `(firm_id, channel, external_id)`), and if any existing contact in the firm matches by email, phone, or document, sets `potential_duplicate = true` and records `duplicate_candidate_ids` on `channel_capture_entries` so staff decide via the existing `contact_merge::merge` flow.

When more than one contact matches on the winning identifier for a verified identity, capture likewise never auto-merges: it attaches to the highest-priority candidate, sets `potential_duplicate = true`, stores `duplicate_candidate_ids` on `channel_capture_entries`, and logs `crm.contact.potential_duplicate_flagged`.

### 3. Consent Mirroring & Opt-Out

- `contact_consents` accepts all unified channels (`whatsapp`, `client_portal`, `manual`, `website_form`, `website_chatbot`, `telefone`, `presencial`, `staff`) and the `whatsapp_messaging` purpose.
- A channel never creates business-initiated messaging permission (`whatsapp_messaging`) by itself; inbound WhatsApp messages open only the 24-hour customer service window without setting `opted_in_at`.
- Explicit opt-in/opt-out (`whatsapp_opt_in`) mirrors into `contact_consents` (`whatsapp_messaging`) and `whatsapp_threads.opted_out_at`. Opt-out on any channel (`SAIR`/`PARAR` on WhatsApp or staff revocation in CRM) is honoured across all channels.

### 4. Source Attribution, Idempotency, Schema & Caps

- `contact_interactions` records `channel`, `entry_point`, and `occurred_at`.
- `channel_capture_entries` stores no message text (all text remains in existing encrypted columns on `contacts`, `contact_interactions`, and `whatsapp_messages`).
- `channel_capture_entries.interaction_id` is cleared via an `AFTER DELETE` trigger on `contact_interactions` (preserving `firm_id` and `contact_id` on interaction deletion, allowing `contact_merge` to reassign `contact_interactions.contact_id`, and keeping `contact_interactions`'s append-only `BEFORE TRUNCATE` trigger intact); firm scoping is enforced via `channel_capture_entries.firm_id`.
- Capture is idempotent per `(firm_id, channel, external_id)` via a unique index on `channel_capture_entries`.
- Public-channel capture (`website_form`, `website_chatbot`, `whatsapp`) enforces an atomic hourly cap **uniformly before matching** in `channel_capture_hourly_caps` (`INSERT ... SELECT ... WHERE $5 > 0 ON CONFLICT DO UPDATE ... WHERE created_count < $5 RETURNING created_count`), keyed per source (hashed client IP or sender phone, `DEFAULT_HOURLY_CONTACT_CAP = 30`) alongside a higher per-firm/channel ceiling (`__firm__`, `DEFAULT_FIRM_HOURLY_CAP = 500`). When any cap is hit (or `cap <= 0`), the request is silently dropped (`dropped_by_cap = true`, no contact or entry created) and the HTTP handler returns the exact same thank-you response as success—preventing both existence oracles and cross-source DoS.

### 5. Unified Staff Inbox ("Entradas")

- `GET /erp/crm/captura` (permission `crm.contacts.view`, Inertia `Erp/Crm/Capture`, `encrypt_history(true)`, `Cache-Control: private, no-store`) lists captured entries chronologically with channel badges, filters (`canal`, `status`, `atribuido`, `duplicado`, `resposta`), `potential_duplicate` and `needs_human_reply` markers, and links to `/erp/crm/contacts/{id}`, `/erp/crm/whatsapp/{thread_id}`, and `/erp/juridico/cases/{case_id}`.
- `POST /erp/crm/captura/{id}/atribuir` and `POST /erp/crm/captura/{id}/status` require `crm.contacts.manage`, enforce optimistic `expected_revision` (`409` on conflict), and record `activity_log` entries.

### 6. Retention, Erasure, Export & Key Rotation

- `crm_retention::process` calls `channel_capture::scrub_for_contact` to delete `channel_capture_entries` on contact erasure/anonymization.
- `channel_capture::export_for_contact` provides LGPD portability export of capture metadata as a service function only (no HTTP export endpoint yet; tracked in #76).
- `channel_capture_entries` stores no encrypted columns; all encrypted text remains covered by `sealed:rotate-keys`.
