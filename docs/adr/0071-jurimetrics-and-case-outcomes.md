# ADR 0071: Jurimetrics and Case Outcomes

- **Status:** Accepted
- **Date:** 2026-12-09
- **Issues:** [#71](https://github.com/luisfelipeluis49/actaz/issues/71) (jurimetrics), [#186](https://github.com/luisfelipeluis49/actaz/issues/186) (case outcome, absorbed)
- **Related:** [ADR 0069](0069-management-reports.md) (reports, reused for the Taxa de êxito tab), [ADR 0014](0014-sealed-cases-encryption-and-visibility.md) and [ADR 0064](0064-confidentiality-and-lgpd-controls.md) (case visibility), [ADR 0063](0063-lgpd-data-subject-requests.md) (LGPD export)

## Context

`legal_cases` had no result, so the firm could not compute a win rate (#186), and the reports module deferred the "Taxa de êxito" tab (ADR 0069 §8). Jurimetrics over the firm's own history needs that field and an aggregation that cannot leak the existence of sealed or confidential cases through counts.

## Decision

1. **Outcome on the case.** Migration `2026_12_09_002300_add_case_outcomes` adds `outcome` (`procedente`, `parcialmente_procedente`, `improcedente`, `acordo`, `desistencia`, `extinto_sem_merito`, `outro`, enforced by a CHECK), `outcome_at` (`DATE`), `outcome_amount_cents` (`BIGINT >= 0`) and `revision` (`BIGINT`, default 1). A CHECK keeps the three outcome columns consistent: no outcome means no date and no amount; an outcome needs a date.
   - The issue says "decimal" for the amount. Money is integer cents in this codebase (AGENTS §5.7, like `cause_value_cents`), so the column is `outcome_amount_cents`; the form takes pt-BR reais.
   - `outcome_at` is a `DATE`: it is a calendar day chosen by the lawyer, so no time-zone conversion is involved anywhere.
   - The values are enum keys, a date and an amount: no free text and no personal data. They stay plain even on a sealed case (like `status` and `cause_value_cents`); erasure of a contact leaves them as anonymous statistics.
   - The outcome is recorded **from the firm's client's side**: `procedente` means the client's claim or defence prevailed.
2. **Editing.** `PUT /erp/juridico/cases/{id}/desfecho` needs `law.cases.manage` and a case the editor can see (`find_visible` first, so a hidden, sealed, foreign or missing case is the same 404; then the policy). The form posts the `revision` it was rendered with. The handler locks the row `FOR UPDATE`, compares the revision first, answers 409 on a mismatch, and otherwise updates and bumps `revision` in the same transaction. A blank outcome clears all three columns. An unchanged save does nothing. The activity row `legal_case.outcome_updated` holds field names only. `revision` guards the outcome only; the other case edits are unchanged.
3. **LGPD.** The contact export (non-sealed cases only, as before) now includes `outcome`, `outcome_at` and `outcome_amount_cents`, and the readable summary names the outcome.
4. **Definitions** (`services::jurimetrics`, pure functions, unit-tested):
   - *Êxito*: `procedente` or `parcialmente_procedente` over the cases decided on the merits (those two plus `improcedente`). Settlements, withdrawals and dismissals without merits are outside the denominator.
   - *Acordo*: `acordo` over every case with a recorded outcome.
   - *Duração*: whole days from `opened_on` to `outcome_at`, over cases with both dates and an ordered pair.
   - *Wilson interval*: the score interval at z = 1.96, in basis points. Statistics use `f64`; money never does.
5. **Dimensions.** Practice area, court and comarca, phase, responsible member, client type (`contacts.is_company`) and month of the outcome, filtered by the outcome month range (the reports rule: inclusive `AAAA-MM`, at most 36 months) and an optional responsible member.
6. **No leaking through counts.**
   - Facts come from `LegalCase::visible_to` in SQL, so a sealed or confidential case the viewer cannot see changes no count. Other firms never reach the query.
   - Min-cell suppression: a group with fewer than 5 cases is dropped without a placeholder row. A success or settlement rate needs 5 cases behind it, the average duration 5 cases with both dates. When fewer than 5 cases remain in the whole period, nothing is reported at all.
   - The output holds counts, enum keys, basis points and member names: no title, client name or sealed text.
7. **Estimate.** For an open case (`active` or `suspended`) the rate among similar closed cases: same practice area and court, falling back to the area, never the case itself, over cases decided on the merits, with the Wilson interval and the sample size. Fewer than 10 such cases means "amostra insuficiente": no rate, no interval and no sample size is sent. The case comes from the disclosure-visibility helper (`law.cases.view` plus visibility), so a case the viewer cannot see is a 404, and the picker lists only visible open cases by their stored (placeholder, for sealed) title. The page says it is historical statistics, not legal advice.
8. **Surfaces.** `/erp/juridico/jurimetria` (permission `jurimetria.ver`, seeded to Administrator and AutonomousLawyer; the nav entry follows it) and a sixth tab `exito` in `/erp/relatorios` that reuses the same aggregation by practice area. The tab needs `relatorios.ver` and `jurimetria.ver`; the CSV goes through `export_guard` and `csv_cell` as the other tabs. The tab key is `exito` (not `taxa-de-exito`, which stays a 404 as ADR 0069's test asserts). Pages are `private, no-store`, client-rendered, with an encrypted history.
9. **No model.** Counting and the Wilson formula only. No ML, no LLM; `src/services/agents/` is untouched and `services::jurimetrics` is outside the LLM path guard's scope.

## Consequences

- Rates are descriptive. A firm with few recorded outcomes sees little; that is intended.
- Outcomes must be filled in for the figures to mean anything; older cases start without one.
- Known gaps: court is free text (see `cases.md`), so "same court" is an exact string match. Screenshots are not attached.

## Amendment (2026-12-19, #198)

Migration `2026_12_19_003600_add_case_polo` adds `client_polo` (`ativo`, `passivo`, `terceiro`, enforced by a CHECK) to `legal_cases`. Because it is an enum key with no PII or free text, it stays unencrypted even on sealed cases and is included in the LGPD export of non-sealed cases alongside `outcome`. Jurimetrics adds `"polo"` to `DIMENSIONS` (`["area", "tribunal", "fase", "polo", "responsavel", "cliente", "periodo"]`), supports an optional `polo` query filter, and narrows `estimate()` by `(area, court, polo)` → `(area, polo)` → `(area, court)` → `(area)` (each step still requiring `>= MIN_SAMPLE` merits-decided cases).
