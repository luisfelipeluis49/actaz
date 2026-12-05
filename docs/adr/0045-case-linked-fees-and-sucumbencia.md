# ADR 0045: Case-linked fees and sucumbência

- Status: Accepted
- Date: 2026-12-05
- Issue: #42

## Context

Fee agreements, court-assessed awards, sucumbência, client fee highlights and reciprocal sucumbência must be visible on the case and in Financeiro. Conditional recognition must not create receivables or revenue. Sucumbência belongs to the responsible lawyer or firm according to the lawyer's relationship and any signed split agreement. Case fee data can contain privileged references and must follow the sealed-case visibility rules.

## Decisions

1. Store case fee agreements as append-only versions in `case_fee_agreements`. Supported kinds are fixed contractual, monthly contractual, success-based and hourly (linked to the case's #43 billing configuration). Contract references and retention clauses are encrypted with the application key. The retention clause is available through `case_fees::retention_clause` for #134. File upload and signature storage wait for the Vault (#59).
2. Store fee recognition events in `case_fee_events` with an immutable amount and a guarded stage machine: `previsao_condicional` → `a_receber` → `receita_realizada`. Conditional events create no finance title. `a_receber` creates exactly one receivable title using the existing #47 transaction service. Realization settles that title. An administrator may cancel before realization; cancellation after title creation also cancels the un-settled receivable in the same transaction. Transition dates and encrypted evidence references are append-only in `case_fee_event_transitions`.
3. Receivable titles use the generic description `Honorários advocatícios — Processo/Título nº {title id} — Ref. MM/AAAA`, without case numbers, parties or subject text.
4. Store the firm's legal relationship to each membership in `firm_user.vinculo` (`socio`, `associado`, `empregado`, `autonomo`). Administrators maintain the value. Autonomous lawyers receive 100% of their sucumbência; partners assign 100% to the firm. Employees and associates require an effective signed split agreement in `sucumbencia_split_agreements`. Without one, the full amount is held under `sucumbencia_pendente_rateio`. With one, the firm and lawyer shares are recorded in `case_fee_distributions`; the lawyer share also creates a payable title under the `sucumbencia_devida_advogado` liability category.
5. Reciprocal sucumbência is stored as one sucumbência event for the opposing party and one separate informational client obligation. The latter is not a firm payable. The API requires both gross amounts and rejects a zero amount; it never creates a net title.
6. A destaque request references one matching contractual agreement and event. It can become ready for protocol only when the agreement has a written contract reference and a court-filing date. A closed case requires explicit confirmation and returns a warning; an already issued event returns a separate warning. Protocol remains an explicit user action.
7. Case pages and the Financeiro event list enforce finance permission and case visibility. Sealed-case references are masked as `Processo restrito`; pages and agreement history use `private, no-store`. Audits are written in the same transaction and contain only identifiers and kinds/stages, not amounts or privileged text.

## Accounting boundary

The #47 settlement guard requires exactly one ledger entry to match the full title-settlement amount and category. Its undo path reverses that linked entry through the title-settlement service, while fee distributions and any lawyer payable are append-only. The fee distribution subledger records ownership and the lawyer payable in a third-party liability category, but the received sucumbência title is still recognized at its gross amount in existing revenue reports. Posting synthetic revenue and liability adjustments without an integrated settlement/undo lifecycle would leave stale balances after a reversal or repeated settlement. Safe net recognition needs a follow-up extension to the #47 settlement and reversal lifecycle; this ADR does not modify #50 tables. The subledger and payable title must not be read as proof that generic revenue reports already net the lawyer share.

## Consequences

- Recognition, title creation, settlement, distribution and audit writes are atomic and follow the finance firm-first lock order.
- The 70/30 split for R$ 20.000,00 produces R$ 14.000,00 for the firm and a R$ 6.000,00 payable title for the lawyer.
- No split is presumed for an employee or associate. The amount remains in the holding category until a valid agreement applies to the realization date.
- Agreement, transition, evidence, split reference, reciprocal evidence and destaque references are encrypted and participate in application-key rotation.
- Cash-flow receivables originate only from finance titles, so conditional events do not enter projected cash flow.
- Rule details follow `docs/domain/finance-legal-rules.md` rules 1, 2, 3, 4, 5 and 17.
