# ADR 0082: Plain-Language Case-Act Explanations for Clients with a Deterministic Numeric-Fact Guard

- **Status:** Accepted
- **Date:** 2026-12-20
- **Issue:** #220; changed by #519 (`confidencial` cases in the portal)
- **Related:** ADR 0013 (DJEN publications), ADR 0014 (sealed cases), ADR 0021 (CRM intake & consent), ADR 0051 (agent audit), ADR 0057/0060 (WhatsApp Cloud API & 24h window), ADR 0058 (Client Portal), ADR 0073 (public process monitoring), ADR 0075 (PII redaction gate)

## Context

Brazilian clients frequently struggle to understand raw court publications (`publications`) and process movements (`process_movements`) written in procedural jargon (*citação*, *despacho*, *decisão interlocutória*, *sentença*, *trânsito em julgado*, *audiência*). However, handing raw case acts to an LLM and sending the output directly to clients introduces three unacceptable legal risks:

1. **Hallucinated numbers, dates, amounts, or statutory citations:** an LLM inventing a deadline date, monetary value, CNJ number, or article number could mislead a client into missing an obligation or misunderstanding a ruling.
2. **Confidentiality and sealed-case leaks:** sealed cases (*segredo de justiça*, Art. 189 CPC), and strict-seal cases must never have their text sent to an LLM or surfaced on the Client Portal or WhatsApp. This module must not send the text of a `confidencial` case to an LLM or to WhatsApp either; its own client may read an approved explanation in the portal.
3. **Unreviewed outbound legal communication & backfill floods:** under the Estatuto da OAB and firm governance, a lawyer must review and approve any client-facing explanation before it is published or sent. Moreover, importing historical movements during a monitor's first sync (`first_sync = true`) must never trigger client drafts or notifications.

## Decision

### 1. Grounded Plain-Language Explanations (`src/services/case_act_explanations/`)

We introduce a dedicated `case_act_explanations` table and service (`src/services/case_act_explanations/`) supporting eight canonical Brazilian procedural act kinds:

`citacao`, `audiencia`, `sentenca`, `transito`, `despacho`, `decisao`, `publicacao`, `movimentacao`.

Each explanation is uniquely keyed per `(firm_id, source_kind, source_id)` where `source_kind` is `'publication'` or `'process_movement'`, and stores:
- `structured_facts_json_encrypted`: `APP_KEY`-encrypted JSON snapshot of the structured source facts used for grounding and deterministic verification.
- `draft_text_encrypted`: `APP_KEY`-encrypted plain-language `pt-BR` draft.
- `approved_text_encrypted`: `APP_KEY`-encrypted lawyer-approved text (set only upon explicit approval).
- `status`: `'draft' | 'approved' | 'sent' | 'rejected'`, guarded by optimistic `revision` locking (`FOR UPDATE`) and terminal-state replay protection.
- `used_fallback` and `guard_rejected_tokens_json`: audit fields recording whether the deterministic numeric-fact guard rejected LLM output and which non-PII numeric/statutory tokens triggered the fallback.

### 2. Deterministic Numeric-Fact Guard (`guard.rs`)

Before any LLM-generated draft is persisted, `verify_numeric_facts(candidate, &facts)` extracts every structured numeric and statutory token from both the `StructuredActFacts` source snapshot and the candidate text:

1. **Dates:** `dd/MM/yyyy`, `dd/MM/yy`, `YYYY-MM-DD`, and `DD de <mês> de YYYY`, normalized to canonical ISO dates (`YYYY-MM-DD`) so equivalent formats (e.g., `2026-12-20`, `20/12/2026`, `20 de dezembro de 2026`) match deterministically, along with their component day/year tokens.
2. **Currency amounts:** `R$ ...` normalized to canonical numeric form.
3. **Percentages:** `\d+(?:[.,]\d+)?%`.
4. **CNJ numbers:** `\d{7}-\d{2}\.\d{4}\.\d\.\d{2}\.\d{4}`.
5. **Statutory references:** `art.`/`artigo`, `Lei`/`Decreto`/`LC`/`EC`/`MP`, `§`, and `Súmula` (`Súmula Vinculante`).
6. **Times and standalone numbers:** `14h30`, `14:30`, ordinals (`1º`, `2ª`), and any remaining digit sequences.

**Fail-closed rule:** if even a single extracted token in the LLM candidate is absent from the normalized allowed set derived strictly from `StructuredActFacts`, the candidate is **completely discarded** (`GuardVerdict::Rejected { rejected_tokens }`) and replaced deterministically by `static_fallback_explanation(&facts)` — a vetted `pt-BR` template per `act_kind` containing only facts present in `facts` (and verified against the same guard). Every static template ends with a neutral informational disclaimer and makes no legal-advice or outcome predictions.

### 3. Strict Eligibility, Privacy & Historical-Backfill Gates (`eligibility.rs`)

Draft generation and approval fail closed unless all of the following hold inside `firm_id`:
- The case exists in the firm (uniform `404` across firms).
- The case is **released to its client** (`LegalCase::is_released_to_client`, ADR 0058): `portal_enabled`, not sealed, not `strict_seal`, not `sigiloso`.
- The case has a linked `contact_id` whose `Contact` exists in the firm and is active (`anonymized_at IS NULL`).
- **`confidencial` cases (#519):** this module sends no text to a model or to WhatsApp (`eligibility::text_may_leave`). The draft is the static template of the act, and the approval offers the portal only; `send_whatsapp` is refused. An explanation of a publication that a lawyer publishes in the portal becomes one of the released items of the case. The WhatsApp assistant (ADR 0060) answers its client from everything that is released on the case: the status summary, the published movements with such a text, deadlines and open document requests. They go into its prompt, so a released text of a `confidencial` case does reach a model and WhatsApp when its client asks there. That is today's behaviour, and the approval form says so; whether `confidencial` cases are to be taken out of the assistant is an open question to the owner.
- **No historical backfill:** automatic/batch hooks call `skip_if_initial_backfill(is_initial_backfill)` so the initial history sync of a `ProcessMonitor` (`first_sync = true`, imported as `lida`) never creates drafts or notifies clients.
- **Immediate resealing revocation:** when a case is sealed or becomes `sigiloso` (`LegalCase::follow_sealing`), all `case_act_explanations` for that case immediately have `portal_visible = false` and non-rejected rows are marked `rejected`.

### 4. PII Redaction Gate & Auditability

All LLM calls obtain their `LlmProvider` exclusively via `crate::services::pii_redaction::factory` (ADR 0075, enforced by `tests/llm_redaction_guard.rs`), ensuring CPF, CNPJ, OAB, CNJ, email, and phone identifiers are redacted before reaching any external model. Every draft generation, approval, WhatsApp dispatch, and rejection writes an id-only, zero-PII event to the append-only `activity_log` (`case_act_explanation.draft_generated`, `case_act_explanation.approved`, `case_act_explanation.sent`, `case_act_explanation.rejected`).

### 5. Mandatory Lawyer Approval & Channel Delivery (`workflow.rs`)

Drafts are never auto-approved or auto-sent. Approval requires `LegalCasePolicy::update`, a `FOR UPDATE` row lock, matching `revision` (`409` on mismatch), and a non-terminal status (`sent` and `rejected` cannot be replayed):
- **Client Portal (`publish_to_portal`):** sets `portal_visible = true` (and syncs `publications.portal_visible` and `portal_summary_encrypted` when `source_kind == "publication"`). `GET /portal/processos/{id}` surfaces only `status IN ('approved', 'sent') AND portal_visible = true` rows for cases released to the client.
- **WhatsApp (`send_whatsapp`):** checks the contact's active WhatsApp thread, opt-in/opt-out consent (ADR 0021/0057/0060), and 24-hour customer-care window. Inside the 24h window (`session_24h`), sends the lawyer-approved plain-language explanation. Outside the 24h window (`utility_template`), sends **only** the reviewed neutral `pt_BR` Utility template `atualizacao_portal` with a generic non-confidential subject (`"andamento processual"`), never exposing case details outside the 24h window.

### 6. LGPD Lifecycle & Key Rotation

- `sealed:rotate-keys` re-wraps all three encrypted columns (`structured_facts_json_encrypted`, `draft_text_encrypted`, `approved_text_encrypted`).
- Contact erasure / LGPD partial anonymization hides (`portal_visible = false`) and scrubs/deletes the contact's `case_act_explanations`.
- Contact merge moves `contact_id` to the surviving contact.
- LGPD data-subject export includes the approved explanations of `normal` cases, and those of any other case that the client can read in the portal now: released case, published explanation. Never those of a case in secrecy.
- When a case gets another client, its explanations leave the portal and their revision grows. The portal shows an explanation only to the contact it belongs to. A lawyer can approve one again: it then belongs to the case's client of that moment.
- When a publication moves to another case, its explanation leaves the portal of the old case and its revision grows. It can no longer be approved there (409). A new draft in the new case takes the row over, with that case and its client. One that is already sent or rejected stays final; staff can still write the summary of the publication by hand.
- Member removal nullifies `generated_by_user_id`, `approved_by_user_id`, and `rejected_by_user_id`.

## Consequences

- Clients receive clear, lawyer-reviewed `pt-BR` explanations without exposing them to hallucinated dates, amounts, or statutory citations.
- Sealed cases, non-portal cases, and historical monitor backfills are deterministically excluded at the backend boundary.
- All encrypted text, consent checks, and LGPD lifecycle paths remain consistent with the rest of ActaZ.
