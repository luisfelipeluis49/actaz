# ADR 0069: Management Reports

- **Status:** Accepted
- **Date:** 2026-12-06
- **Issue:** [#73](https://github.com/luisfelipeluis49/actaz/issues/73)
- **Related:** [ADR 0033](0033-crm-conversion-reports.md) (CRM conversion reports, reused for Conversão and Perdas), [ADR 0014](0014-sealed-cases-encryption-and-visibility.md) and [ADR 0064](0064-confidentiality-and-lgpd-controls.md) (case visibility), [ADR 0047](0047-vault.md) (Vault), #66 (templates), #67 (signatures), #68 (obligations)

## Context

Firm admins need management figures over data that already exists: the CRM funnel, cases, tasks and receivable titles. The module map reserved `/erp/adm/relatorios` as a placeholder. Nothing aggregates across modules yet, and a naive aggregate would leak the existence of sealed or confidential cases through counts.

## Decision

1. **One page, five tabs, read-only.** `/erp/relatorios?aba=kpis|tarefas|financeiro|conversao|perdas`, with `de` and `ate` as inclusive months (`AAAA-MM`, the CRM rule, capped at 36 months) and an optional `responsavel`. The placeholder route is replaced and the ADM navigation now points here. No new source data and no schema change, so there is no migration.
2. **Permissions.** `relatorios.ver` opens the page and every CSV. The Financeiro tab also needs `finance.view`. Both checks run before the query string is read. Exports additionally need `export.data` through `export_guard` (rate limit and `export_logs`). Administrators hold every permission through the seeder, so the seeder is the only change.
3. **Visibility before totals.** Case-linked rows come from `LegalCase::visible_to`, the single predicate used across the ERP (sealed cases need case membership or `law.cases.all.view`). The visible set is applied before any count, sum or bucket. A sealed case the viewer cannot see changes no total. Other firms' rows never reach the query.
4. **Reuse.** Conversão and Perdas call `crm_reports::summary`, so the funnel SQL and the retained erased-lead aggregates are not duplicated.
5. **Definitions.**
   - *Processos abertos*: cases with status `active` or `suspended`, a snapshot at request time.
   - *Novos clientes*: contacts of type `client` created in the period.
   - *Contratos ativos*: open cases with `contracted_fee_cents` set. This is an interpretation; a dedicated contract record would replace it.
   - *Idade média*: whole days from `opened_on` to today, over open cases.
   - *Tarefas*: open means not `done`; overdue means open with `due_on` before today; completed counts `completed_at` in the period (America/Sao_Paulo). Grouped by assignee.
   - *Financeiro*: receivable titles (`receber`, not cancelled) issued in the period. Recebido is the sum of non-reversed settlement principal. Em aberto is amount minus paid. Vencido and the aging buckets (1–30, 31–60, 61–90, over 90 days) use the days past `due_on` in America/Sao_Paulo.
6. **Money** stays in integer cents. The page formats BRL and basis points, and the CSV carries raw integers.
7. **CSV** uses `export_guard::csv_cell` on every text cell, so formulas such as `=HYPERLINK` are neutralised. Responses are `private, no-store`. Headers are pt-BR, as in the finance exports.
8. **Taxa de êxito is deferred.** `legal_cases` has no outcome column (won, lost, settled). Adding one is a product and schema decision, tracked as a follow-up rather than guessed here.

## Consequences

- No schema change and no new personal data, so ROPA and retention entries are unchanged.
- The Financeiro aggregation runs in Rust over one SQL result. The smoke test covers an empty firm only; the populated path is a known gap.
- `responsavel` applies to KPIs and Tarefas. The CRM tabs and Financeiro show a note instead, since the CRM summary has no responsible filter.
- Reports read live data, so the figures move as work is recorded. Nothing is cached.
