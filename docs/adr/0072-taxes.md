# ADR 0072: Taxes Module (Estimates)

- **Status:** Accepted
- **Date:** 2026-12-09 (updated 2026-12-23 for 2027 rules, [#473](https://github.com/luisfelipeluis49/actaz/issues/473); 2026-12-25 for the presumption increase and the end of the Simples cash basis, [#506](https://github.com/luisfelipeluis49/actaz/issues/506))
- **Issue:** [#72](https://github.com/luisfelipeluis49/actaz/issues/72), [#473](https://github.com/luisfelipeluis49/actaz/issues/473), [#506](https://github.com/luisfelipeluis49/actaz/issues/506)
- **Related:** [ADR 0035](0035-finance-core.md) (fiscal settings, ledger), [ADR 0037](0037-finance-payables-receivables.md) (titles and settlements), [ADR 0039](0039-consolidated-invoicing.md) (invoices and withholding), [ADR 0044](0044-finance-budgets-books-and-retention.md) (recognition-basis books, accountant CSVs), [ADR 0062](0062-user-lifecycle-revocation-sod.md) (SoD, member removal), [ADR 0086](0086-nfse-issuance.md) (NFS-e issuance, CBS/IBS rates and `tax_start`), #69 (client-facing calculators, out of scope), #81 (legal review round)

## Context

Law firms in Brazil pay taxes on their own revenue under the Simples Nacional, the Lucro Presumido or the Lucro Real, plus the municipal ISS. The finance module already records receipts, invoices and the withholdings clients apply (IRRF, CSLL, ISS, and legacy pre-2027 CSRF). Nobody turns that into "what do we owe this month". This ADR adds a monthly **estimate** with a tax profile, a "conferido" snapshot and a CSV. It files nothing, pays nothing and talks to no government system. Every page carries "Estimativa — confirme com seu contador."

Out of scope: NFS-e issuance, DCTF/EFD/DEFIS filings, payroll taxes, purchase-credit bookkeeping for CBS/IBS, client-facing calculators (#69).

## Decision

### 1. No second source of truth

- `firms.tax_regime` (`simples_nacional`, `lucro_presumido`, `lucro_real`, `carne_leao`), `firms.legal_form` and `firms.revenue_recognition` (`caixa`, `competencia`) stay on `firms` (ADR 0035). The config page shows them read-only with a link to Finanças.
- The firm's municipal ISS rate (`firms.iss_rate_bps`, up to 5%) and fixed-ISS flag (`firms.iss_fixo`) live on `firms` and are edited once on Faturamento (ADR 0039).
- The 30% CBS/IBS reduction confirmation (LC 214/2025, art. 127) and the Simples Nacional `regApIBSCBSSN` choice (`1`, `2`, or `3`) live on `firm_nfse_settings` and are edited once on Faturamento (ADR 0086). The tax config page displays both read-only with a link to Faturamento.
- `lucro_real` is shown as "Lucro Real (apuração manual)". For `autonomo_pf` / `carne_leao` the module does not apply: pages say so and every write returns 422.

### 2. Model (`2026_12_09_002400_create_taxes` and `2026_12_23_004960_estimate_taxes_from_2027`)

| Table | Purpose |
| --- | --- |
| `firm_tax_profiles` | One row per firm, created with the firm (trigger) and backfilled. Holds Simples annex (`III`, `IV`, `V`), an RBT12 override **scoped to one month**, fixed ISS per professional & count (for `iss_fixo`), Lucro Presumido rates (presumption, IRPJ, IRPJ additional & threshold, CSLL) as integer basis points / cents, and due days 1–31 (`das_due_day`, `darf_due_day`, `iss_due_day`). `2026_12_23_004960_estimate_taxes_from_2027` drops the retired columns `iss_mode`, `iss_rate_bps`, `pis_bps`, `cofins_bps`, and `withholding_defaults`, preserving any non-default typed `iss_rate_bps` in `firms.iss_rate_options` if it differed from `firms.iss_rate_bps`. `revision` is bumped on every save; saving locks the row `FOR UPDATE` and refuses a stale `revision` with 409. |
| `tax_period_confirmations` | Append-only snapshots of a month: `UNIQUE (firm_id, period_month, sequence)`, the regime, basis, rule version, profile revision, the totals, the full computation (`computed` JSONB) and its SHA-256. A DB trigger rejects UPDATE, DELETE and TRUNCATE. The only allowed change is removing the actor on member removal (the user id becomes NULL and a pseudonym is stored), with every other column identical. |

The snapshots hold aggregates only (no client names or documents), so contact erasure, contact merge and the LGPD contact export need no hook, and nothing is encrypted or rotated. The only personal data is the member who edited the profile or conferiu a month: `services::member_removal` calls `taxes::pseudonymize_member_in`. `tests/contact_consent_migration.rs` needs no new drop, since no new table references `contacts`.

### 3. Single start date (`tax_start` = `2027-03-01`)

ActaZ does not ship before 2027 and uses the single `nfse::tax_start()` date (ADR 0086; currently `2027-03-01` per the STF agreement in ADIs 8053 and 8071).

- **Months before `tax_start`** are never calculated for any regime (`not_calculated = "antes_do_inicio"`): `lines` is empty, totals display `"Não calculado"` (never zero as if nothing were due), the CSV writes a single `"não calculado"` row, and `confirm` rejects them with 422. Revenue for the month is still shown.
- **Historical confirmed snapshots** created before the rule change stay readable with their original `pis`, `cofins`, and `csrf_cents` fields and identical SHA-256 digests (`credits.csll_cents` is omitted from JSON when zero; `not_calculated` is omitted when `None`).
- Moving `tax_start` via `TaxStartOverride` in tests makes `services::taxes`, invoicing previews, CSV exports, and UI notices follow automatically.

### 4. Revenue base

- **Caixa (cash):** entries of `receita` categories by `occurred_on`, excluding `reembolso_despesas`, signed (reversals subtract). Client funds (`passivo_terceiros`), transfers and personal items are never revenue. The cash received on an invoice is **net** of the withholdings, so the withheld amount (`irrf_cents + csll_cents + csrf_cents + iss_cents`) is added back: each settled part of the invoice's fee title carries the same share of IRRF, CSLL, legacy CSRF and ISS, taken from the cumulative settled total (reversed settlements net out at the reversal date) so the parts add up exactly. A federal withholding typed by hand (`typed_withheld_cents`, #485) is added back in the same way.
- **Simples Nacional from 2027:** always accrual, whatever `firms.revenue_recognition` says (§5). The setting itself is not changed.
- **Competência (accrual):** the same recognition as the accrual book (ADR 0044): issued invoices by competence month (`gross_cents`, fees only), receivable titles without an issued invoice and entries that are not settlements of a title, all restricted to `receita` categories other than `reembolso_despesas`.
- **Credits** are the withholdings stored on issued invoices (cash: proportional to what was settled; accrual: the invoice's own competence month). Both the report summary and the per-tribute lines show **CSLL withheld (`csll_cents`) separately from IRRF**; legacy `csrf_cents` is shown only when non-zero. **A typed amount is never a credit**, because nobody told ActaZ how much of it is IRRF, CSLL, PIS or COFINS. If the period has one, the page says so (warning `retencao_digitada`), also for Lucro Real.

### 5. Rules and rounding (2027+)

All arithmetic is integer: cents, basis points (0,01%) and parts per million, with `i128` intermediates. **Each tribute is rounded half-up to the cent once**, from the unrounded product (CBS/IBS/ISS split uses half-to-even via `nfse::split_fee`, matching the official CBS/IBS calculator ADR003). No floating point, no LLM. `RULE_VERSION` (`services::taxes::calc`, currently `"2026-12-25.1"`) changes whenever a table or rule changes.

#### Lucro Presumido (2027+)

- **PIS and COFINS are retired** from 2027+ estimates and `"CSRF 4,65%"` wording is removed for 2027+ periods.
- **IRPJ and CSLL:** Base = revenue × presumption (32% default), plus the increase below. IRPJ 15% of its base; additional 10% of the IRPJ base above R$ 20.000 per month; CSLL 9% of its base (editable in profile).
- **Presumption increase above R$ 5M a year** ([LC 224/2025](https://www.planalto.gov.br/ccivil_03/leis/lcp/Lcp224.htm), 26/12/2025, art. 4º §2º II *a*, §4º VII and §5º, with §4º VII as written by [LC 239/2026](https://www.planalto.gov.br/ccivil_03/leis/lcp/Lcp239.htm), 24/11/2026, art. 4º): the presumption percentages rise by **20%** (32% becomes 38,4%) on the revenue above the limit.
  - **Dates** (LC 239/2026, art. 15): inciso I, the first day of the fourth month after publication (**2027-03-01**) for taxes under Constitution art. 150 III *c* or art. 195 §6º, which is the **CSLL**; inciso II, **2027-01-01** for the others, which is the **IRPJ** (the income tax is outside art. 150 III *c*, art. 150 §1º). Before each date the increase is 10% (LC 224/2025).
  - **Limit** ([IN RFB 2.305/2025](https://www.in.gov.br/web/dou/-/instrucao-normativa-rfb-n-2.305-de-31-de-dezembro-de-2025-679001861), 31/12/2025, art. 15, as written by [IN RFB 2.306/2026](https://www.in.gov.br/web/dou/-/instrucao-normativa-rfb-n-2.306-de-22-de-janeiro-de-2026-682798613), 22/01/2026): R$ 1.250.000,00 per quarter (§2º); the increase applies to what is above it (§3º); what a quarter did not use goes to later quarters of the same year (§4º); in the last quarter the part above is what the year has above R$ 5M less the parts of the earlier quarters (§5º III). The IN still says 10%: LC 239/2026 changes the percentage, not these rules.
  - **In the monthly estimate** (`calc::quarter_limit`, `calc::month_excess`): the months of a quarter fill its limit in their order, so the three months add up to the quarter's figure. Months before `tax_start` count against the limit although they are not calculated. An unused limit counts only from a quarter that ActaZ has revenue from its first day or before; otherwise missing history would lower the estimate (§9º makes the limit proportional for a firm that started during the year, which this also respects).
  - **Example:** R$ 1.000.000,00 in each of January, February and March 2027. January is under the limit: IRPJ R$ 48.000,00, CSLL R$ 28.800,00. February has R$ 750.000,00 above it: IRPJ base R$ 368.000,00 (IRPJ R$ 55.200,00), CSLL base R$ 344.000,00 at 10% (CSLL R$ 30.960,00). March has R$ 1.000.000,00 above: both bases R$ 384.000,00 (IRPJ R$ 57.600,00, CSLL R$ 34.560,00).
  - The page shows the part above the limit and warns `presuncao_majorada`. In October to December, when earlier quarters paid more increase than the year confirms, it warns `presuncao_ajuste_anual` (§5º I *b* and II *b* let the firm recalculate and deduct; the estimate does not, so it stays on the higher side).
- **CBS and IBS:** Calculated on the **services of the month (accrual)** even when the firm uses cash-basis recognition for IRPJ/CSLL (**LC 214/2025, art. 10**), split from the agreed fee with `nfse::split_fee` using the firm's single ISS rate (`firms.iss_rate_bps`, or none when `iss_fixo` / `reg_esp_trib = 6`), the confirmed 30% reduction for regulated professions (**LC 214/2025, art. 127**, CST `200` / `200052`) or full rate (`000` / `000001`), and the statutory rates of the year (**2027:** CBS 10,4% = 10,5% of Senate Resolution 61/2026 art. 1 minus 0,1 pp of LC 214/2025 art. 347; IBS 0,05% state + 0,05% city per LC 214/2025 art. 344; with 30% reduction: CBS 7,28% and IBS 0,07%). Missing ISS rate (`sem_aliquota_iss`), unconfirmed/missing reduction choice (`sem_resposta_reducao`), missing year rates (`ano_sem_aliquotas`), or `iss_fixo` with zero configured amount (`iss_fixo_sem_valor`) returns `not_calculated`. Purchase credits are not deducted (warning `cbs_ibs_sem_creditos`).
- **ISS:** Taken on `vServ` from the same `split_fee` (when rate-based) or `iss_fixed_per_professional_cents × iss_professionals_count` (when `iss_fixo` / Sociedade Uniprofissional, Decreto-Lei 406/1968 art. 9º §§1º–3º).
- **Credits:** IRRF (`irrf_cents`) credits IRPJ (basic, then additional); withheld CSLL (`csll_cents`, 1% per Lei 10.833/2003 arts. 30–31 as amended by LC 214/2025 art. 509 and IN RFB 2.356/2026 art. 6) credits CSLL; retained ISS (`iss_cents`) credits ISS. If a pre-2027 invoice with legacy `csrf_cents` (4,65%) is settled in 2027+, its 1% CSLL share (`100/465`, half-up) credits CSLL and the retired 3,65% PIS/COFINS share is reported as excess credit so nothing is silently lost. A credit never exceeds the estimate; excess is shown and not carried forward. If the period includes an invoice emitted before `tax_start` with `contributions_calculated = false` and no typed amount, warning `retencao_nao_calculada` is shown.
- **Due dates:** `darf_due_day` (25) for IRPJ/CSLL and `iss_due_day` (10) for ISS; **CBS and IBS** use day 31 (clamped to the last day of the following month, moved to Friday if on a weekend — last business day of the next month per **Resolução CGIBS 6/2026** and **Decreto 12.955/2026, art. 45**).

#### Simples Nacional (2027–2028)

- **Tables (2027–2028):** **LC 214/2025, art. 519 & Anexos XX–XXII**, **Resolução CGSN 196/2026, art. 3º** and, for Anexo V, [Resolução CGSN 199/2026](https://www.in.gov.br/web/dou/-/resolucao-cgsn-n-199-de-18-de-dezembro-de-2026-752249777) (18/12/2026, art. 3º) replace PIS and COFINS inside the DAS distribution with **CBS and IBS**. Brackets 1–5 keep their nominal rates and deductions; bracket 6 (R$ 3,6M–4,8M) nominal rates change to **32,90%** for Anexo III (deduction R$ 648.000,00), **32,90%** for Anexo IV (advocacia, art. 18 §5º-C IV; deduction R$ 828.000,00; CPP remains outside the DAS with warning `cpp_fora_do_das`), and **30,40%** for Anexo V (deduction R$ 540.000,00). Years `>= 2029` return `not_calculated = "ano_sem_aliquotas"` until 2029+ tables are enacted.
- **Formula:** `DAS = revenue × (RBT12 × nominal − deduction) / RBT12` in one integer expression, rounded half-up once (LC 123/2006 art. 18 §1º; Resolução CGSN 140/2018 art. 25).
- **RBT12 window (2027+):** **LC 214/2025, art. 517** shifts RBT12 to the accrual revenue (`competencia`) of the 12 months ending **two months before** the period (`[month - 13, month - 1)`, excluding the immediately preceding month, per LC 123/2006 art. 18 §1º). If zero while the month has revenue, RBT12 = month revenue × 12 (`proporcional`). A profile override applies only to the month it names (`informado`). Warnings flag short history (`rbt12_historico_curto`), exceeding the R$ 3,6M sublimit (`acima_sublimite_simples`, LC 123/2006 art. 13-A: ISS and IBS paid outside the DAS), and exceeding the R$ 4,8M ceiling (`acima_limite_simples`, last bracket used).
- **`regApIBSCBSSN` (all three options):**
  - **Option `1` (CBS and IBS inside the DAS):** calculates the DAS with the 2027–2028 table.
  - **Unset (`None`):** calculates the DAS assuming option `1` and displays warning `simples_opcao_nao_informada` directing the firm to confirm the choice on Faturamento.
  - **Option `2` (CBS in the DAS, IBS outside / regular regime):** returns `not_calculated = "simples_ibs_fora_do_das"` (revenue still shown; cannot be confirmed).
  - **Option `3` (CBS and IBS both outside the DAS / regular regime):** returns `not_calculated = "simples_ibscbs_fora_do_das"` (revenue still shown; cannot be confirmed).
- **No cash basis from 2027:** [Resolução CGSN 190/2026](https://www.in.gov.br/web/dou/-/resolucao-cgsn-n-190-de-4-de-agosto-de-2026-724454118) (04/08/2026, effects from 2027-01-01, art. 9º) rewrites art. 16 of Resolução CGSN 140/2018: the base is the gross revenue *earned* in the month ("receita bruta total mensal auferida"). [Resolução CGSN 196/2026](https://www.in.gov.br/web/dou/-/resolucao-cgsn-n-196-de-16-de-novembro-de-2026-745832719) (16/11/2026, art. 2º) rewrites art. 2º §§8º–9º-A: revenue is earned when the operation is invoiced. A Simples month of 2027 or later is estimated by accrual; if the firm is still set to `caixa`, warning `simples_regime_caixa` says so.
- **Revenue of 2026 not received (art. 144-C):** the same Resolução CGSN 196/2026 (art. 1º, in force on publication) adds art. 144-C to Resolução CGSN 140/2018: a firm on cash basis in 2026 adds to the base of **December 2026** what it had not received by 31/12/2026, instalments not yet due included; receiving it later adds nothing (§1º). ActaZ does not calculate December 2026. The page shows the total it knows (`cash_basis_end.rs`) for any month up to December 2027, with the due date of that DAS: what was open on 2026-12-31 of revenue titles with competence up to December 2026 (with the taxes the client of an invoice withholds), plus revenue entries without a title received later. It is a notice apart from the estimate, so it is not part of a snapshot. ActaZ keeps no history of the recognition setting, so a firm now on `competencia` sees it too, worded as a condition.
  - **Example:** an invoice of R$ 10.000,00 with IRRF of R$ 150,00 and R$ 4.925,00 paid on 20/12/2026, and one of R$ 2.000,00 not paid: the total is R$ 7.000,00. A payment in April 2027 adds nothing to April.
- **No withholdings:** clients do not withhold IRRF or CSLL from Simples firms, so no credits apply.

#### Lucro Real (apuração manual)

- Shows the month's gross revenue and withheld credits (`IRRF`, `CSLL retida`, `ISS retido`, and legacy `CSRF` if non-zero); calculates no tribute (`apuracao_manual`).

### 6. Open legal questions (`TODO(legal)`)

1. **CBS and IBS in the base of IRPJ and CSLL (Lucro Presumido):** No RFB act has excluded CBS and IBS stated apart on the note from the IRPJ/CSLL revenue base. ActaZ keeps the full fee in the base (conservative, higher estimate) and shows warning `irpj_csll_base`. The page says that a firm that wants to leave them out should first file a formal consultation (Cosit) or go to court, before the first quarter falls due in April 2027.
2. **Hybrid Simples Nacional (`regApIBSCBSSN` options `2` and `3`):** Subtracting the IBS share (option `2`) or CBS + IBS shares (option `3`) from the DAS and estimating the regular-regime IBS/CBS payable requires tracking purchase credits and the exact sublimit/hybrid partition rules (LC 214/2025 art. 517; Resolução CGSN 196/2026). ActaZ marks options `2` and `3` as not calculated rather than guessing.
3. **CSLL of the first quarter of 2027:** the increase changes from 10% to 20% on 1 March, inside a quarterly assessment (Lei 9.430/1996 art. 1º). No act of the Receita Federal found up to 2026-12-25 says how to split the quarter and its limit. ActaZ gives each month the increase of its own days, and the months fill the limit in their order (so the part above the limit falls on the later months). The other reading is 20% on the excess of the whole quarter, because the assessment closes on 31 March; it gives a higher figure than the one used here. No figure shown today changes, since January and February are not calculated and March already takes 20%.
4. **Simples Nacional cash-basis end:** whether Finanças should lock `revenue_recognition = competencia` for Simples firms (the estimate already ignores `caixa` from 2027; the books of ADR 0044 still follow the setting).
5. **Due dates and holidays:** Bank, national and municipal holidays are not applied to DAS/DARF/ISS/CBS/IBS due dates (only Saturday/Sunday anticipation to Friday is applied). The general CBS/IBS due date (last business day of the following month) is conservatively earlier than the transitional 2027 schedule in **Ato Conjunto RFB/CGIBS 15/2026** (following the earlier-date reading in `AGENTS.md §6`).
6. **Public-body sales in Lucro Presumido monthly totals:** Public-body invoices have a 39,7% CBS/IBS reducer (Senate Resolution 61/2026 art. 2); the monthly aggregate estimate splits total revenue as private-client fees without separating public-body invoices.

### 7. "Conferido"

`POST /erp/adm/impostos/conferencias` (`impostos.gerir`) with the month, the profile `revision` and the SHA-256 of the computation the member saw. In one transaction: the profile row is locked and its revision checked (409 if stale), the month is recomputed, and a different digest means the data moved under the member (409). Only months that have ended and are calculated (`not_calculated == None`) can be conferidos. A second conference with identical values is refused (409); with changed values it adds `sequence + 1` and the earlier snapshot stays. The page shows whether the live values still match the last snapshot (and omits the mismatch message when the live month is `not_calculated`).

### 8. Permissions, SoD, tenancy

`impostos.ver` (page, snapshots, CSV) and `impostos.gerir` (profile, conferir) are seeded in the `adm` area; the Administrator profile receives both. The CSV also needs `exportar.dados` and goes through `export_guard` (rate limit, `export_logs`, activity); every text cell is formula-neutralised; `nosniff`, `private, no-store`. Every query is scoped by `firm_id`; a snapshot of another firm is 404. **SoD:** the module creates and settles no titles, entries or reconciliations, so no new SoD rule is needed and the existing finance rules are untouched; it reads the ledger only.

### 9. Invoice integration

The invoicing page shows a read-only "Prévia das retenções" on each draft. It calls `invoicing::preview_withholding`, using the same rules `emit` uses (the firm's fiscal facts, whether the client is a company and Simples Nacional status, public-body status, and `tax_start`), as of today. A test asserts the preview equals what `emit` stores.

## Known gaps

- Purchase credits for CBS and IBS are not tracked; CBS/IBS estimates are gross outputs (upper bound).
- Hybrid Simples Nacional (`regApIBSCBSSN` options `2` and `3`) is not calculated.
- IRPJ/CSLL are assessed quarterly; the monthly estimate uses the monthly R$ 20.000 additional threshold.
- The presumption increase counts only the revenue registered in ActaZ: a year with revenue missing may have more above the limit. The deduction of the last quarter (IN RFB 2.305/2025 art. 15 §5º) is not calculated.
- In the Simples, the law counts revenue when the fiscal document is issued; ActaZ uses the competence month.
- ActaZ keeps no history of the tax regime. A firm that left the Simples in January 2027 gets no notice about its December 2026 DAS, and a firm that joined in 2027 and is set to `caixa` is told that the cash-basis rule applies to it.
- A firm that registers its old 2026 titles but not all its 2027 revenue has its first quarters treated as known, so the missing revenue counts as unused limit and lowers the increase, with no warning when nothing is left above the limit.
- The total of 2026 revenue not received misses services without an invoice or title, and instalments registered with a competence of 2027. Money received in 2026 for services invoiced in 2027 would be counted again by accrual.
- Excess credit is not carried to later months; no compensation (PER/DCOMP).
- Bank, national and municipal holidays are not applied to due dates.
- Lucro Real is manual (revenue and withholdings shown, no tribute calculated).
- Simples proportionality for firms with less than 12 months relies on the data in ActaZ or the per-month override.
