# ADR 0045: Case-linked fees and sucumbência

- Status: Accepted
- Date: 2026-12-05
- Issue: #42

## Context

Fee agreements, court-assessed awards, sucumbência, client fee highlights and reciprocal sucumbência must be visible on the case and in Financeiro. Conditional recognition must not create receivables or revenue. Sucumbência belongs to the responsible lawyer or firm according to the lawyer's relationship and any signed split agreement. Case fee data can contain privileged references and must follow the sealed-case visibility rules.

## Decisions

1. Store case fee agreements as append-only versions in `case_fee_agreements`. Supported kinds are fixed contractual, monthly contractual, success-based and hourly (linked to the case's #43 billing configuration). Contract references and retention clauses are encrypted with the application key. The retention clause is available through `case_fees::retention_clause` for #134. File upload and signature storage wait for the Vault (#59).
2. Store fee recognition events in `case_fee_events` with a guarded stage machine: `previsao_condicional` → `a_receber` → `receita_realizada`. Conditional events create no finance title. The `a_receber` transition creates one or more receivable titles through #47 and records each in append-only `case_fee_event_titles`. A title's category and amount define the ownership allocation; split-title links keep superseded title history. An event becomes realized only after every current title is fully settled through #47. Partial settlements remain visible as partial. A normal #47 reversal reopens the event when any current title is no longer fully settled. An administrator may cancel before realization; cancellation cancels every current unsettled title in the same transaction. Transition dates and encrypted evidence references are append-only in `case_fee_event_transitions`.
3. Contractual, success and court-assessed receivable titles use the generic description `Honorários advocatícios — Processo/Título nº {title id} — Ref. MM/AAAA`, without case numbers, parties or subject text.
4. Store the firm's legal relationship to each membership in `firm_user.vinculo` (`socio`, `associado`, `empregado`, `autonomo`). Administrators maintain the value. At `a_receber`, an autonomous lawyer in an `autonomo_pf` firm receives one title under `sucumbencia_devida_advogado`; a partner receives one title under revenue category `honorarios_sucumbencia`. Employees and associates require an effective signed split agreement in `sucumbencia_split_agreements`. With an agreement, two receivable titles are created from the opposing party: the firm's share under `honorarios_sucumbencia` and the lawyer's share under `sucumbencia_devida_advogado` (`passivo_terceiros`). The lawyer share is rounded down to whole cents and any remainder belongs to the firm. Without an agreement, one title is created under `sucumbencia_pendente_rateio` (`passivo_terceiros`); the amount is never presumed to be firm revenue.
5. When a later split agreement applies to a pending holding title that has never been settled, cancel that title and atomically reissue the firm and lawyer receivable titles. Keep the supersession links and audit the reissue. For an already paid holding title, the current #47 transfer and adjustment primitives do not provide a category reclassification with an integrated reversal. Reject reclassification with a clear message and leave the amount in `sucumbencia_pendente_rateio` until a dedicated append-only movement is designed. `TODO(#47)` tracks that extension.
6. When a lawyer share is realized, create a `pagar` title under `sucumbencia_devida_advogado`; settling that title reduces the liability. A receiving-title reversal cancels the unpaid lawyer payable. If that payable was already paid, require that its payment be reversed first.
7. Reciprocal sucumbência is stored as one sucumbência event for the opposing party and one separate informational client obligation. The latter is not a firm payable. The API requires both gross amounts and rejects a zero amount; it never creates a net title.
8. A destaque request references one matching contractual agreement and event. It can become ready for protocol only when the agreement has a written contract reference and a court-filing date. A closed case requires explicit confirmation and returns a warning; an already issued event returns a separate warning. Protocol remains an explicit user action.
9. Case pages and the Financeiro event list enforce finance permission and case visibility. Sealed-case references are masked as `Processo restrito`; pages and agreement history use `private, no-store`. Audits are written in the same transaction and contain only identifiers and kinds/stages, not amounts or privileged text.

## Accounting boundary

The #47 lifecycle remains one ledger entry per title settlement and reverses that entry through the same title. A split sucumbência creates separate receivable titles before settlement: only the firm's title uses revenue category `honorarios_sucumbencia`; the lawyer and holding titles use `passivo_terceiros` categories and are excluded from revenue reports. Thus R$ 20.000,00 at 70/30 creates a R$ 14.000,00 revenue title and a R$ 6.000,00 liability title. Autonomous and pending-holding receipts create no revenue; a partner's title is fully revenue. No synthetic ledger entry or netting is used.

Each title's settlement and reversal stays inside #47. The fee-event lifecycle synchronizes after that transaction has updated title status; realization waits for all current titles, while reversal returns a partially unpaid event to `a_receber`. A paid holding amount cannot yet be reclassified safely, so it remains a third-party liability and the reclassification endpoint rejects the action until an append-only, reversible movement is implemented. This does not change #50 bookkeeping tables.

## Consequences

- Recognition, title creation, split reissue, settlement synchronization, ownership distribution and audit writes are atomic and follow the finance firm-first lock order.
- A 70/30 split for R$ 20.000,00 books R$ 14.000,00 as firm revenue and R$ 6.000,00 as a third-party liability; the later payable title settles that liability.
- No split is presumed for an employee or associate. An unpaid holding title can be replaced when a valid later agreement applies; a paid amount stays held until safe reclassification exists.
- Agreement, transition, evidence, split reference, reciprocal evidence and destaque references are encrypted and participate in application-key rotation.
- Cash-flow receivables originate only from finance titles, so conditional events do not enter projected cash flow. Third-party liability titles remain outside revenue and cash-flow totals.
- Rule details follow `docs/domain/finance-legal-rules.md` rules 1, 2, 3, 4, 5 and 17.
