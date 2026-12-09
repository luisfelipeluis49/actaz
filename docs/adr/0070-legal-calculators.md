# ADR 0070: Legal Calculators

- **Status:** Accepted
- **Date:** 2026-12-09
- **Issue:** [#69](https://github.com/luisfelipeluis49/actaz/issues/69)
- **Related:** [ADR 0011](0011-deterministic-deadline-engine.md) (deterministic Rust, never an LLM), [ADR 0067](0067-expiration-and-obligation-alerts.md) (civil-date helpers reused here)

## Context

Lawyers need quick, reproducible simulations: correcting a debt, estimating labour severance, computing a percentage
fee, and simulating instalments. The issue asks for pure Rust functions with worked examples, decimal arithmetic, no
network access and no stored client data.

## Decision

1. **Pure functions** live in `src/services/calculators/` (`mod.rs`, `severance.rs`, `fixed.rs`). They do no I/O, and the
   HTTP handler (`src/http/handlers/law/calculators.rs`) only parses input and serialises results. Nothing is persisted
   and no agent tool calls them.
2. **Money is `i64` cents; rates are parts per million (`Ratio`)**, parsed from pt-BR text (`1,5` = 1,5%, at most four
   decimals). Products run in `i128` with checked operations, so overflow becomes a validation error. No `f32`/`f64`.
3. **Rounding rule:** half-up to the cent (`.5` away from zero), applied once per stored value (each monthly index step,
   each instalment interest, each severance item).
4. **Validation:** amounts must be between R$ 0,01 and R$ 100 000 000,00; monthly rates 0%..10%; instalments 1..360
   months; periods up to 60 years and 600 index months; end before start is rejected. Errors are pt-BR field messages.
5. **Indices:** the user types the monthly rate of every month in the period; the table `calculator_indices` is not
   created in this release (the issue made it optional) and no index is fetched. Missing, duplicate or extra months are
   rejected. The start month's index is not applied.
6. **Interest:** simple is `P × r × days / 30`; compound is `P × (1+r)^⌊days/30⌋` with the remaining days pro-rated
   linearly. A month is a 30-day commercial month.
7. **Severance** (dismissal without just cause, notice paid in cash): balance of salary (days ≤ 30), notice of 30 days
   plus 3 per full year after the first (cap 90, Lei 12.506/2011), proportional 13º and vacation with the 15-day
   fraction rule (Lei 4.090/1962), vacation + 1/3, and the 40% FGTS fine over a balance informed by the user. The
   assumptions are shown beside every result. No overdue vacation, overtime or variable pay.
8. **Instalments:** Price (constant instalment, the last absorbs the rounding residual) and SAC (constant amortisation,
   the last takes the remainder); amortisations always sum to the principal.
9. **Permission:** `calculadoras.usar`, granted to the Administrator and the lawyer profiles, enforced in the handler
   and in the navigation. Results carry the pt-BR disclaimer "simulação, não substitui parecer".

## Consequences

- `TODO(legal)`: the 30-day commercial month, linear pro-rating inside compound interest, ignoring the start month's
  index, projecting the notice into the 13º and vacation counts, and applying the 15-day rule to vacation. Until
  Gemini's answers in #81 arrive these are shown as assumptions, and each change needs tests citing the rule.
- No client data is stored, so there is no retention or LGPD surface beyond request logs.
- A firm-maintained index table can be added later without changing the calculator signatures.
