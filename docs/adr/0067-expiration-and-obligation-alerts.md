# ADR 0067: Expiration and Obligation Alerts

- **Status:** Accepted
- **Date:** 2026-12-06
- **Issue:** [#68](https://github.com/luisfelipeluis49/actaz/issues/68)
- **Related:** [ADR 0011](0011-deterministic-deadline-engine.md) (deadline engine, not involved), [ADR 0019](0019-retention-and-erasure.md) (retention), [ADR 0047](0047-vault.md) (Vault), [ADR 0062](0062-user-lifecycle-revocation-sod.md) (member lifecycle), [ADR 0064](0064-confidentiality-and-lgpd-controls.md) (confidentiality, `in_app_notifications`), [ADR 0065](0065-ged-document-lifecycle-retention.md) (GED lifecycle), #101 (notification inbox and channels, M7), #60 (document validation, suggestions only), #76 (LGPD export)

## Context

Contracts and documents carry dates that matter: renewals, powers of attorney, certificates, fee-agreement milestones, payment and filing obligations. Nobody is warned today. Court deadlines already have a deterministic engine ([ADR 0011](0011-deterministic-deadline-engine.md)) and must not be duplicated. This ADR adds **obligation records** for documents and contracts, a daily alert job that uses the existing minimal `in_app_notifications` table, and a "Vencimentos" page.

## Decision

### 1. Not a procedural deadline

A `document_obligations` row has a civil `due_on` date in America/Sao_Paulo. It is **not** a procedural or substantive deadline (`Deadline`): there is no court calendar, no business-day rule, no suspension, and the deadline engine is never called. `rule_version` does not change. Nothing here computes a legal limitation or court date.

### 2. Model

| Table | Purpose |
| --- | --- |
| `document_obligations` | Firm-scoped record: `kind` (`vencimento_documento`, `renovacao_contrato`, `validade_procuracao`, `validade_certidao`, `obrigacao_pagamento`, `obrigacao_entrega`, `outro`), `title_encrypted`, `notes_encrypted`, optional `legal_case_id`, `contact_id`, `vault_document_id` (composite firm FKs), `due_on`, recurrence, `lead_days`, `responsible_user_id`, `status` (`aberta`, `cumprida`, `renovada`, `cancelada`), snooze fields, `revision`, actor columns. |
| `document_obligation_events` | Append-only history of every change: action, from/to status, actor, `reason_encrypted`. |
| `document_obligation_alerts` | One claim per `(firm_id, obligation_id, due_on, slot)`. |

**Encryption and append-only.** `title_encrypted`, `notes_encrypted` and `reason_encrypted` are encrypted with the app key and covered by `sealed:rotate-keys` (`document_obligations::rotate_encrypted_fields`). The history table has no reject-mutation trigger. It is append-only by application convention. The only later writes are the scrubs in §8 (erasure and member removal), which null the reason and replace the actor with a pseudonym, so the event trail survives without the content. This avoids a GUC bypass for erasure.

### 3. Recurrence and civil-date arithmetic

- Every occurrence is computed from the **series start** (`series_start_on`) plus `occurrence_index` periods, never from the previous occurrence's clamped date. A monthly series starting 31 Jan 2028 goes 29 Feb, 31 Mar, 30 Apr. A yearly series starting 29 Feb 2028 goes 28 Feb 2029 and then 29 Feb 2032.
- `monthly` and `yearly` clamp to the last day of the target month. This is not Civil Code art. 132 §3º: a renewal must never slip into the next month.
- `custom_days` (1–3660) adds whole civil days to the series start.
- `recurrence_ends_on` stops the series: a renewal past the end creates no successor.
- Day counts use an exact Gregorian day number, so differences never depend on the time zone or on DST. `due_on` is a DATE: no `AT TIME ZONE` is applied to it.
- Tests: 31 Jan monthly, 29 Feb yearly, custom days across the end of a year, and day differences across month, year and leap boundaries (`tests/document_obligations.rs`).

**Renewal.** `renovada` closes the row and creates the successor in the same transaction. A recurring obligation gets the next occurrence. A one-off obligation needs an explicit `next_due_on`, otherwise the request is refused. A successor copies the encrypted fields in SQL (nothing is decrypted), links back through `renewed_from_id`, and starts `aberta`.

### 4. Alert schedule

The daily job `document_obligations.sweep` runs at 08:00 São Paulo (11:00 UTC) under an advisory lock.

For an open obligation with `days_until = due_on − today` (São Paulo):

- **Before the due date:** the tightest configured lead time that still covers the days left, i.e. the smallest `L >= days_until`. An obligation created 5 days out gets the 7-day alert once, never the 30- and 15-day alerts as well. Leads are `1..90` days, at most six, default `30,15,7,1`.
- **On the due date:** slot `0`.
- **Overdue:** one slot per started week, `-ceil(days_overdue / 7)`, so the alert repeats weekly until the obligation is closed.

**Snooze.** `snoozed_until` suspends claims. Snooze is bounded to 1–14 days, with a reason, and at most three snoozes per obligation. When the snooze ends, only the slot that applies on that day is claimed. The slots that passed during the snooze are **not** replayed.

### 5. Idempotency and concurrency

For each obligation, the sweep runs in its own `db::transaction`:

1. `SELECT … FOR UPDATE` on the obligation, and re-checks `status = 'aberta'`, the snooze and the slot.
2. `INSERT INTO document_obligation_alerts … ON CONFLICT DO NOTHING RETURNING id`. If nothing is returned, another worker or an earlier run already claimed the slot, so the transaction ends with no notification.
3. Notifications are inserted in the same transaction. A rollback removes both the claim and the notifications, so a failed run is retried cleanly.

The advisory lock serialises whole sweeps. The claim makes a retry or a second worker harmless even without the lock. Tests simulate the other worker by inserting the claim row directly, then assert zero notifications.

### 6. Recipients and confidentiality

- Recipients are the **responsible member** (when active) and, for a case-linked row, the **case team** (`legal_cases.responsible_user_id` and `case_members`).
- Every candidate must be an active member (`active AND status = 'ativo' AND removed_at IS NULL`).
- A case-linked row needs `LegalCase::disclosure_visibility` for that user. A vault-linked row needs `VaultDocument::is_visible_to` for that user. A row linked to both needs both. This is the same rule the Cofre and the case pages apply, so a sealed or confidential item never notifies a user who cannot see it.
- When the responsible member is missing, suspended or removed, the **active admins who can see the item** get a reassignment notice ("Vencimento sem responsável ativo"). Members removed from responsibility (member removal, §8) follow the same path.
- **No escalation for an invisible responsible member.** If the responsible member is active but cannot see the case, nobody is notified. Admins are not contacted about it. This is deliberate: it avoids a side channel that would reveal the item to others.
- **Notification text carries no content.** `in_app_notifications.title` and `body` are plaintext and are not covered by key rotation or erasure. So they contain the pt-BR kind label, the due date (`dd/MM/yyyy`), the days left and a `link_url` to the page. They never contain the obligation title, the notes, or any document or case text. The page shows the title after its own visibility check. The spec's "title and due date" is an upper limit, not a requirement.

### 7. Page, permissions and export

- Route `GET /erp/juridico/vencimentos`, rendered with `encrypt_history(true)` and `cache-control: private, no-store`. Groups: **Vencidos**, **Esta semana** (0–7 days), **Próximos 30 dias**, **Depois**, and **Encerrados** when the status filter is `todas`.
- Filters: kind, responsible (`me`, `none` or a member), case, status. A row hidden from the user never appears, even in a filter.
- **Permission `vencimentos.gerir`** (granted to Administrator and Autonomous lawyer): creating, reassigning, and closing or snoozing any visible row. A responsible member may also close or snooze their own rows, without the permission. Any active firm member may view the page (rows are then filtered by visibility).
- Cross-firm and hidden rows give **404**. A row the user can see but may not act on gives **403**. A stale `revision` gives **409** (the stale-tab guard). A terminal row (already cumprida, renovada or cancelada) rejects a replay with 409.
- CSV `GET /erp/juridico/vencimentos/exportar.csv` goes through `export_guard::authorize_and_check_rate_limit` (`EXPORT_DATA_PERMISSION` and the per-minute limit), `csv_cell` (formula neutralisation) and `record_export`. It exports the same visible rows as the page, without the notes column being the only exception: notes are included, as they are the user's own visible data.
- All strings are pt-BR (`resources/js/i18n/vencimentos.ts` and the server-side messages).

### 8. Erasure, merge, removal and export

- **Case purge** (`retention::purge_scope`, after the case's 5-year period): obligations linked to the purged case are deleted. Their events and alert claims cascade.
- **Contact erasure** (`lgpd_requests::deletion`): the obligations of that contact have their title and notes replaced by `[removido]`, the contact link is cut, and the event reasons are cleared.
- **Contact merge** (`contact_merge`): obligations move from the source to the target contact.
- **Member removal** (`member_removal`): `responsible_user_id` and the actor columns are cleared, and history actors become pseudonyms. The next sweep then notifies the admins to reassign.
- **LGPD contact export** (#76, `lgpd_requests::export`): the contact's obligations are included in the JSON package and in the text report as section 12.
- **Vault erasure** (`vault::erase_document_and_versions_in`): the obligations of the erased document keep their date and status, lose the document link (`vault_document_id`), and their title and notes are replaced by `[removido]`.

### 9. Scope not implemented here

- **Per-firm default lead times:** the lead times are stored per record. A firm-level default is a follow-up.
- **Dashboard counter:** skipped (the ERP home has no existing hook for it).
- **#60 suggestion for `validade_documento`:** skipped. No LLM call and no automatic creation are added here.
- **Vault page link prefill:** the store endpoint accepts `vault_document_id` and checks visibility. The link from the Cofre document page is a follow-up.
- **Notification inbox and channels:** #101 (M7). `in_app_notifications` is the only channel.
- **Client-fund and fee milestones:** out of scope, per the issue.

## Consequences

- Obligations are operational reminders, not legal conclusions. Their lead times and the overdue cadence are product defaults. A lawyer may later review them with the rest of the legal review (`TODO(legal)` in [retention.md](../domain/retention.md) and [ropa.md](../domain/ropa.md)).
- Every new table is covered by erasure, merge, removal, LGPD export and key rotation, and is listed first in the migration-test drop list (`tests/contact_consent_migration.rs`).
