# ADR 0073: Public Data Extraction and Process Monitoring

- **Status:** Accepted
- **Date:** 2026-12-09
- **Issue:** [#70](https://github.com/luisfelipeluis49/actaz/issues/70)
- **Related:** [Spike 0007](../spikes/0007-publication-sources.md) (DataJud and aggregators), [ADR 0013](0013-publication-sources.md) (publication sources; DJEN publications stay in #27), [ADR 0011](0011-deterministic-deadline-engine.md) (deadlines are never created by a movement), [ADR 0014](0014-sealed-cases-encryption-and-visibility.md) and [ADR 0017](0017-strict-secrecy-and-sealed-case-view-log.md) (sealed cases), [ADR 0064](0064-confidentiality-and-lgpd-controls.md), [ADR 0067](0067-expiration-and-obligation-alerts.md) (daily sweep pattern), [ADR 0068](0068-electronic-signatures.md) (env-gated provider adapter)

## Context

Lawyers want the court movements (andamentos) of the firm's own cases without checking each court site. Spike 0007
compared the sources:

- **DataJud public API.** Its terms of use (v1.2, items 3.3 and 3.8) forbid commercial use and the collection of
  third-party personal data, and it was unreliable in testing. It is blocked pending legal review and CNJ authorisation.
- **Court-site scraping.** Not allowed (terms of use and abuse rules of the tribunals).
- **Commercial aggregators** (Judit, Escavador, Codilo, Digesto). They are the compliant path. Judit publishes prices and
  a rate limit (180 requests a minute per key).

DJEN publications are a separate flow (#27) and are not touched here.

## Decision

1. **No DataJud adapter and no scraping.** Neither is implemented, and a test keeps their names out of the module.
   Revisit DataJud only if CNJ authorises commercial use in writing (then it is a new adapter behind the same trait).
2. **`ProcessDataSource` trait** (`src/services/process_monitoring/`). It takes a `MovementQuery` that holds only the 20
   CNJ digits and the `J.TR` court code, never a case struct, so "the provider receives only the CNJ number" holds by
   construction. The fake source records every query so a test can assert it.
3. **`JuditProcessDataSource`** is enabled by `JUDIT_API_KEY` (and `JUDIT_REQUESTS_BASE_URL`). Without a key the feature is
   disabled and the pages say "monitoramento não configurado". The endpoint paths, the `api-key` header and the response
   shape are **unverified** against a Judit sandbox and isolated in `judit.rs`. The key travels in a sensitive header and
   is never logged. Errors carry a fixed reason code only (no URL, body or CNJ number).
4. **Tables** (migration `2026_12_09_002500`):
   - `process_monitors`: one per case (`UNIQUE (firm_id, legal_case_id)`), the CNJ digits sealed with `APP_KEY` for every
     case (so the sweep never reads a sealed case's text), the court code, the provider, `active`, `last_checked_at`,
     `last_error` (a reason code), `consecutive_failures` and a `revision` for stale tabs.
   - `process_movements`: unique `(firm_id, source, source_movement_id)`, `occurred_at`, `code`, the description **always
     encrypted** (so sealing or unsealing a case later needs no migration), a keyed digest of the item
     (`raw_sha256`, HMAC under an `APP_KEY`-derived subkey, so it cannot be used to guess a sealed text), a status
     (`nova`, `lida`, `triada`) and a `revision`.
5. **Daily sweep** (`process_monitoring.sweep`, 12:00 UTC = 09:00 in São Paulo, `on_one_runner`, no overlap). It checks
   active monitors of the configured provider that were not checked in the last 20 hours, oldest first, at most 300 a run.
   - Rate limited: one fetch at a time, spaced 700 ms (one fetch costs up to two upstream requests, so about 170 a minute
     against Judit's 180). The first HTTP 429 ends the run and pauses the process-wide limiter for 60 s; unreached monitors
     come first next time. The job never sleeps for minutes.
   - Idempotent: `INSERT … ON CONFLICT DO NOTHING RETURNING id`. Only inserted rows count as new and notify, so a retry or a
     second worker sends nothing twice. An answer that arrives after the monitor was switched off is dropped.
   - **Baseline:** the first check of a monitor imports the history as `lida` and notifies nobody; later discoveries are
     `nova`. This avoids a flood of "new" items when monitoring is enabled on an old case.
   - Failures store a reason code in `last_error` and bump `consecutive_failures`; the sweep continues with the next monitor.
6. **Notifications** (`processo.andamento`) never carry the case title, number or movement text, for any case. Recipients
   are the case's responsible lawyer, the case team and the member who enabled the monitor, each an active member who
   passes `LegalCase::disclosure_visibility` (so a member outside a sealed or strict allow-list is never told).
7. **Movements never create deadlines** (AGENTS.md §5.5). "Triar" only records that a person looked at the movement; the
   page links to the existing deadline form. The deadline engine stays manual.
8. **Sealed cases.** Monitoring is allowed because the provider receives only the CNJ number. Movement text is visible only
   through the case page and the monitoring page, both behind `LegalCase::visible_to`; any other case is a uniform 404. The
   module has no LLM code, nothing under `src/services/rag`, `agent_routing`, `agent_runtime`, `whatsapp` or
   `channel_capture` reads `process_movements` (a test enforces it), and `src/services/agents/` stays two files.
9. **UI (pt-BR).** The case page has an "Andamentos" section (the page has no tabs) with mark-as-read and "Triar" using the
   movement `revision`; `/erp/juridico/monitoramento` (permission `monitoramento.gerir`, granted to Administrator and
   AutonomousLawyer) enables and disables monitoring per case and shows status and errors.

## LGPD

The aggregator is an **operator** that receives only CNJ numbers of the firm's own cases. A CNJ number identifies a
proceeding, not a person, but the answer it returns contains party data that ActaZ then stores. `TODO(legal)`: sign a DPA
with the chosen aggregator and confirm the basis (Art. 7º VI for the firm's case work) in the final legal review (#81).
ROPA row 25 and `retention.md` record the flow.

- **Export (ADR 0064):** movements of a contact's non-sealed, normal-confidentiality cases are included.
- **Erasure:** movements are case records. They follow the case: the retention job deletes the monitor (and, by cascade,
  the movements) of a finally archived case, and a case-level erasure (`purge_case`) does the same. A contact erasure keeps
  the case, as it keeps the case row.
- **Contact merge:** a no-op, because the tables carry no `contact_id`.
- **Member removal:** `created_by_user_id`, `read_by_user_id` and `triaged_by_user_id` are cut. Actor history lives in
  `activity_log`.
- **Key rotation:** `sealed:rotate-keys` re-wraps `cnj_number_encrypted` and `description_encrypted`. `raw_sha256` is a keyed
  digest that nothing looks up, so it needs no re-computation.

## Consequences

- A paid aggregator is a new third-party dependency and a processor. The feature is off until a key is configured.
- The Judit adapter cannot be trusted until a sandbox run confirms its shapes (known gap).
- A provider that edits a movement after we stored it is not re-synchronised: the first stored version wins (known gap).
- Court-site scraping and DataJud stay out. A different aggregator is a new adapter behind the same trait.

## Amendment (2026-12-10): sealed cases are not monitored

Sending the CNJ number of a sealed case (*segredo de justiça*, Art. 189 CPC) to a third-party aggregator is a disclosure
the owner and legal have not approved. Until they decide, monitoring of sealed cases is **disabled**:

- `enable()` rejects a sealed case with the same error as a non-judicial case (no existence leak); the candidate list
  leaves sealed cases out.
- The daily sweep skips every existing monitor whose case is sealed (for example, a case sealed after monitoring began).
  The monitor stays, inactive in effect, and resumes if the case is unsealed.
- Reversing this needs owner and legal sign-off, recorded here.

## Amendment (2026-12-19): Court-filing automation scope (#211, ADR 0079)

Per the owner decision of 2026-12-10 ([`docs/owner-decisions.md`](../owner-decisions.md)) and [ADR 0079](0079-court-filing-automation.md) ([#211](https://github.com/luisfelipeluis49/actaz/issues/211)):

- **Public process monitoring rules in this ADR stay intact:** DataJud and court-site scraping remain banned for public process monitoring (`src/services/process_monitoring/`), while sealed-case monitoring is governed by the `#204` per-case admin opt-in amendment below.
- **Court-filing automation (`src/services/court_filing/`) is governed by ADR 0079:** Official APIs/MNI are used wherever available; where no official private-lawyer filing API exists, controlled browser automation (RPA) using the **lawyer's own credentials** is permitted strictly under ADR 0079's guardrails (per-act human confirmation per `AGENTS.md §5.6`, per-court rate limits and schedules, zero CAPTCHA solving, zero circumvention of explicit court blocks, full screenshot + receipt `FilingProof`/Vault audit, and automatic fallback to Assisted Filing [#212](https://github.com/luisfelipeluis49/actaz/issues/212)).
- A future read-only PJe MNI `consultarProcesso` adapter behind `ProcessDataSource` is permitted only after homologation validation proving strict ADR 0020 *ciência* avoidance (`incluirDocumentos = false`, no intimation-opening calls).

## Amendment (2026-12-19): Per-case admin opt-in for sealed cases (#204)

Per owner decision (2026-12-10), the total ban above is replaced by an **explicit, revocable per-case Administrator opt-in**:

- **Default off:** every sealed case (`is_sealed = TRUE`) starts with `sealed_monitoring_opted_in = FALSE` (and sealing or re-sealing a case resets any prior opt-in). Without opt-in, `enable()` refuses the case, `candidate_cases()` excludes it, and the daily sweep skips any pre-existing monitor.
- **Administrator-only opt-in:** only an active firm **Administrator** who can see the case (`LegalCase::find_visible` → uniform `404` otherwise, then `LegalCasePolicy::manage_sealed_monitoring`) may authorize monitoring via `POST /erp/juridico/cases/{id}/monitoramento-sigiloso/autorizar`, providing a justification (5–500 chars) and the case's `revision`.
- **Encrypted justification & audit log:** the justification is encrypted at rest (`legal_cases.sealed_monitoring_reason_encrypted`, rotated by `sealed:rotate-keys`), and an append-only `activity_log` entry (`process_monitor.sealed_opt_in_granted`) records who, when, and `legal_case_id` without logging the sealed title, CNJ, or unencrypted reason.
- **CNJ-only disclosure:** once opted in and monitored, `MovementQuery` still sends **only** the 20-digit CNJ number and `J.TR` court code to the aggregator. Imported movements remain encrypted at rest and notifications remain restricted to authorized visible members with no case text.
- **Instant revocation:** an Administrator may revoke via `POST /erp/juridico/cases/{id}/monitoramento-sigiloso/revogar`. In the same database transaction, `sealed_monitoring_opted_in` is cleared, `sealed_monitoring_revoked_at/by` are stamped, any active `process_monitors` row for the case is deactivated (`active = FALSE`), and `process_monitor.sealed_opt_in_revoked` is written to `activity_log`.
- **Member removal:** `member_removal.rs` nulls out `sealed_monitoring_opted_in_by` and `sealed_monitoring_revoked_by` when an administrator leaves the firm; audit history remains in `activity_log`.
