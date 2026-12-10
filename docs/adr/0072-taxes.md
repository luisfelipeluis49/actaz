# ADR 0072: Taxes Module (Estimates)

- **Status:** Accepted
- **Date:** 2026-12-09
- **Issue:** [#72](https://github.com/luisfelipeluis49/actaz/issues/72)
- **Related:** [ADR 0035](0035-finance-core.md) (fiscal settings, ledger), [ADR 0037](0037-finance-payables-receivables.md) (titles and settlements), [ADR 0039](0039-consolidated-invoicing.md) (invoices and withholding), [ADR 0044](0044-finance-budgets-books-and-retention.md) (recognition-basis books, accountant CSVs), [ADR 0062](0062-user-lifecycle-revocation-sod.md) (SoD, member removal), #69 (client-facing calculators, out of scope), #81 (legal review round)

## Context

Law firms in Brazil pay taxes on their own revenue under the Simples Nacional, the Lucro Presumido or the Lucro Real, plus the municipal ISS. The finance module already records receipts, invoices and the withholdings clients apply (IRRF, CSRF, ISS). Nobody turns that into "what do we owe this month". This ADR adds a monthly **estimate** with a tax profile, a "conferido" snapshot and a CSV. It files nothing, pays nothing and talks to no government system. Every page carries "Estimativa — confirme com seu contador."

Out of scope: NFS-e issuance, DCTF/EFD/DEFIS filings, payroll taxes, client-facing calculators (#69).

## Decision

### 1. No second source of truth

`firms.tax_regime` (`simples_nacional`, `lucro_presumido`, `lucro_real`, `carne_leao`), `firms.legal_form` and `firms.revenue_recognition` (`caixa`, `competencia`) already exist with their own write path and trigger (ADR 0035). The tax profile does **not** duplicate them: the config page shows them read-only with a link to Finanças. `lucro_real` is shown as "Lucro Real (apuração manual)". For `autonomo_pf` / `carne_leao` the module does not apply: pages say so and every write returns 422.

### 2. Model (`2026_12_09_002400_create_taxes`)

| Table | Purpose |
| --- | --- |
| `firm_tax_profiles` | One row per firm, created with the firm (trigger) and backfilled. Rates as integer basis points, money as cents, due days 1–31, Simples annex (III, IV, V), an RBT12 override **scoped to one month**, ISS mode (`aliquota` or `fixo_profissional`), informational withholding defaults per client type (JSONB, validated in Rust). `revision` is bumped on every save; saving locks the row `FOR UPDATE` and refuses a stale `revision` with 409. |
| `tax_period_confirmations` | Append-only snapshots of a month: `UNIQUE (firm_id, period_month, sequence)`, the regime, basis, rule version, profile revision, the totals, the full computation (`computed` JSONB) and its SHA-256. A DB trigger rejects UPDATE, DELETE and TRUNCATE. The only allowed change is removing the actor on member removal (the user id becomes NULL and a pseudonym is stored), with every other column identical. |

The snapshots hold aggregates only (no client names or documents), so contact erasure, contact merge and the LGPD contact export need no hook, and nothing is encrypted or rotated. The only personal data is the member who edited the profile or conferiu a month: `services::member_removal` calls `taxes::pseudonymize_member_in`. `tests/contact_consent_migration.rs` needs no new drop, since no new table references `contacts`.

### 3. Revenue base

- **Caixa (cash):** entries of `receita` categories by `occurred_on`, excluding `reembolso_despesas`, signed (reversals subtract). Client funds (`passivo_terceiros`), transfers and personal items are never revenue. The cash received on an invoice is **net** of the withholdings, so the withheld amount is added back: each settled part of the invoice's fee title carries the same share of IRRF, CSRF and ISS, taken from the cumulative settled total (reversed settlements net out at the reversal date) so the parts add up exactly.
- **Competência (accrual):** the same recognition as the accrual book (ADR 0044): issued invoices by competence month (`gross_cents`, fees only), receivable titles without an issued invoice and entries that are not settlements of a title, all restricted to `receita` categories other than `reembolso_despesas`.
- **Credits** are the withholdings stored on issued invoices (cash: proportional to what was settled; accrual: the invoice's own competence month). The profile's withholding defaults are **informational**: invoice emission keeps applying its own rules (IRRF 1,5%, CSRF 4,65% and the firm's ISS settings), and this module never changes invoicing totals.

### 4. Rules and rounding

All arithmetic is integer: cents, basis points (0,01%) and parts per million, with `i128` intermediates. **Each tribute is rounded half-up to the cent once**, from the unrounded product. No floating point, no LLM. `RULE_VERSION` (`services::taxes::calc`) changes whenever a table or rule changes.

- **Simples Nacional.** `DAS = revenue × (RBT12 × nominal − deduction) / RBT12` in one expression (LC 123/2006 art. 18 §1º; Resolução CGSN 140/2018). The effective rate shown is for display only. Annex tables III, IV and V are in `calc.rs`; advocacia is Anexo IV, **which excludes the CPP** (warning shown). RBT12 is the revenue of the 12 months before the period, by the firm's basis. If it is zero while the month has revenue, RBT12 = month revenue × 12 ("proporcional"). A profile override applies **only to the month it names** and is recorded in the snapshot. A warning shows when less than 12 months of revenue exist, and when RBT12 passes R$ 4,8 milhões (the last bracket is used). The Simples collects ISS inside the DAS and clients do not withhold, so no credits.
- **Lucro Presumido.** Base = revenue × presumption (32% default). IRPJ 15% of the base; additional 10% of the base above R$ 20.000 per month; CSLL 9% of the base; PIS 0,65% and COFINS 3% of revenue (cumulative); ISS = rate × revenue, or a fixed amount per professional (sociedade uniprofissional). Defaults are editable in the profile.
- **Credits.** IRRF credits IRPJ (basic, then additional); CSRF is split 1% CSLL / 0,65% PIS / 3% COFINS of the 4,65% (CSLL and PIS rounded half-up, **COFINS takes the remainder** so the parts equal the total); retained ISS credits ISS. A credit never exceeds the estimate; the excess is shown and **not carried forward** (known gap).
- **Lucro Real (manual).** The page shows the revenue and the withholdings; it calculates no tribute.
- **Due dates.** `das_due_day` (20), `darf_due_day` (25) and `iss_due_day` (10) of the following month, clamped to its last day. A Saturday or Sunday moves **earlier** to the Friday (the earlier-date reading, AGENTS.md §6). Holidays are not known: a known gap.

`TODO(legal)` questions are filed in #81: annex tables and the effective-rate rounding; RBT12 proportionality; the 32% presumption, quarterly IRPJ/CSLL and the additional threshold; the CSRF split; fixed ISS inside the Simples; due dates (DAS, DARF) and non-business days. Until Gemini answers, the readings above stand.

### 5. "Conferido"

`POST /erp/adm/impostos/conferencias` (`impostos.gerir`) with the month, the profile `revision` and the SHA-256 of the computation the member saw. In one transaction: the profile row is locked and its revision checked (409 if stale), the month is recomputed, and a different digest means the data moved under the member (409). Only months that have ended can be conferidos. A second conference with identical values is refused; with changed values it adds `sequence + 1` and the earlier snapshot stays. The page shows whether the live values still match the last snapshot.

### 6. Permissions, SoD, tenancy

`impostos.ver` (page, snapshots, CSV) and `impostos.gerir` (profile, conferir) are seeded in the `adm` area; the Administrator profile receives both. The CSV also needs `exportar.dados` and goes through `export_guard` (rate limit, `export_logs`, activity); every text cell is formula-neutralised; `nosniff`, `private, no-store`. Every query is scoped by `firm_id`; a snapshot of another firm is 404. **SoD:** the module creates and settles no titles, entries or reconciliations, so no new SoD rule is needed and the existing finance rules are untouched; it reads the ledger only.

### 7. Invoice integration

The invoicing page shows a read-only "Prévia das retenções" on each draft. It calls `invoicing::withholding_for`, the same function `emit` uses (the firm's fiscal facts, whether the client is a company, and the client's gross and CSRF already issued that month), as of today. A test asserts the preview equals what `emit` stores.

## Known gaps

- IRPJ/CSLL are assessed quarterly; the monthly estimate uses the monthly additional threshold.
- Excess credit is not carried to later months; no compensation (PER/DCOMP).
- Bank, national and municipal holidays are not applied to due dates.
- Lucro Real is not calculated; sub-limit for ISS in the Simples (R$ 3,6 milhões) is not modelled.
- The withholding defaults per client type are informational until invoicing reads them.
- Simples proportionality for firms with less than 12 months relies on the data in ActaZ or the override.
