# ADR 0043: Client funds and accounting statements

- **Status:** Accepted
- **Issue:** #134
- **Related decisions:** [Finance core](0035-finance-core.md), [Payables and receivables](0037-finance-payables-receivables.md), [Consolidated invoicing](0039-consolidated-invoicing.md), [Cash flow and collection](0040-finance-cash-flow-and-collection.md), [Case expenses and reimbursements](0041-case-expenses-and-reimbursements.md), and [Finance legal rules](../domain/finance-legal-rules.md), rules 3, 6, 7, 10 and 23.

## Context

Law firms can receive money that belongs to clients, hold it briefly, deduct authorized contractual fees or documented client expenses, and transfer the remainder. These movements must remain separate from firm revenue, auditable, encrypted where they contain private details, and consistent with the existing finance ledger and reimbursement title lifecycle. Every reduction of a client's held balance needs an immutable accounting statement.

## Decision

### Client-fund receipt and subledger

`client_fund_receipts` accepts a client contact, optional same-client visible case, origin (`levantamento`, `acordo`, `deposito`, `reembolso_parte_contraria` or `outro`), positive integer cents, cleared-on date, encrypted description, holding account and creator. The service writes an `entrada` in `valores_terceiros` (`passivo_terceiros`) and the receipt in one transaction. It never classifies the amount as revenue. Rule 10's opposing-party client-money path in #44 calls this service.

The recommended account kind is `transitoria_terceiros`. `banco` and `caixa` accounts remain allowed after a warning and explicit UI confirmation. The client subledger exposes each client's and receipt's remaining balance as receipts minus statement allocations. No receipt edit, deletion, or other application path reduces that balance.

### Pass-on deadline and internal task

Deadlines use the national holiday calendar from the deterministic deadline support module. The warning date is the second business day after `cleared_on`; the critical date is the fifth business day after it. On or after the warning date, the receipt shows an attention badge; on or after the critical date, it shows a critical badge. An hourly scheduler creates one internal task per overdue receipt. The task is assigned to the case's responsible lawyer when available, otherwise to an active firm administrator. A unique receipt/task link and firm lock make retries idempotent.

### Fee-retention authorization

`fee_retention_authorizations` records the client, optional case scope, creator, kind and encrypted document reference. The reference and any `clausula_contratual` text are encrypted at rest and rewrapped by `sealed:rotate-keys`; clause text is limited to 500 characters. An `autorizacao_especial` stores the signed-document reference and signature date; file upload waits for Vault #59. Revocation is auditable and an authorization with `revoked_at` cannot support a later retention. A positive retained-fee amount requires exactly one legal basis: a valid authorization for the same client and, when case-scoped, each receipt's case; or an append-only `case_fee_agreements` version with a non-empty encrypted retention clause, matching both the receipt client and case and effective on the transfer date. A later version supersedes an earlier one only from its own effective date. The statement item stores the agreement version id, preserving the basis used when the statement was issued. Client funds calls `case_fees::retention_clause` to validate and render the agreement clause.

### Immutable statement and ledger effects

Finance managers create a statement from one or more outstanding receipts belonging to one client. The snapshot stores each receipt's origin, cleared date and allocated cents; the authorization or case fee agreement version used for retained fees; each retained reimbursement expense and its corresponding ledger entry; the manual tax amount and encrypted optional description; transfer date; encrypted proof reference; and the non-negative net passed on. The optional client transfer details or PIX key are encrypted per contact and can be manually deleted. They are automatically purged when the final statement brings that client's subledger balance to zero.

The statement and its receipt/expense detail rows are append-only; database triggers reject update, delete and truncate. A per-firm/year counter is locked inside the transaction, so successful statements receive gapless sequential numbers and a failed transaction consumes no number. A database constraint trigger locks each receipt and rejects allocations whose active total exceeds the receipt amount. Reversals are separate append-only records; reversed allocations no longer consume the active balance. There is no delete path; records remain available for at least five years.

All statement effects use the existing finance and reimbursement services in the same transaction:

- Each receipt's net amount is a distinct `saida` from `valores_terceiros` on that receipt's deposit account. Retained fee, expense and tax amounts are also recorded as separate liability `saida` entries on that account, so each receipt item links to the real ledger entries for its allocation. A statement requires receipts held in the same account; mixed-account statements return 422 rather than creating an implicit transfer.
- Fee retention selects specific open invoice receivables or case-fee event titles for the same client and case, and settles them through the shared #47 path in the statement transaction. An invoice receivable with no direct case link matches a receipt's case when one of its invoice lines comes from that case. The retained amount cannot exceed the selected titles' open balance; a free-standing retention requires explicit confirmation and is allowed only when there is no open fee title for that client and case. When the client has a monthly or fixed fee, a free-standing retention also says which open month or instalment it pays, or that it is an amount of its own, so that the same fee is not billed again ([ADR 0099](0099-agreed-fees-and-the-client-invoice.md)). An older statement can be answered on its page. The normal #47 lifecycle hook recomputes a case-fee event's stage after settlement or reversal. Any active boleto or PIX charge on a title selected for retention is queued for cancellation in the same transaction, including partial retention. If the provider later reports payment after cancellation, the existing `pago_apos_cancelamento` reconciliation handles it; a new charge can be issued for the remaining title balance.
- A free-standing contractual fee is a `saida` from `valores_terceiros` on the holding account and an `entrada` in `honorarios_contratuais` on the firm's selected account. If both account selections are the same, the pair is an explicit category reclassification with no net cash movement.
- Retained reimbursements are a `saida` from `valores_terceiros` and a matching reimbursement-category `entrada` or #47 title settlement on the firm's selected account. A title-backed expense is allocated by #47; without a title, the #44 expense lifecycle marks it reimbursed. The immutable statement-expense link records the resulting finance entry, preventing the expense from being charged again.
- Withheld tax is a `saida` from `valores_terceiros` on the holding account and is recorded in the snapshot, not as firm revenue.

The client-facing print page shows the client and case number only, includes the authorizing clause (or authorization reference and signature date), and identifies each retained expense by its description, date, and proof reference when available. It contains no team-member names or ERP navigation. The CSV includes statement totals and receipt/expense detail, safely quotes cells, and filters statements tied to cases the viewer cannot see. Statements for sealed cases are available only to users who can view every linked case. Relevant pages encrypt Inertia history and return `private, no-store`.

Only the dedicated client-fund reversal flow can unwind receipt or statement ledger entries. It records an immutable reversal with an encrypted reason, rewrapped by `sealed:rotate-keys`, reverses all associated ledger legs and allocations atomically, and restores the lifecycle state of retained expenses. Generic ledger reversal returns 422 for any settlement produced by an active client-funds statement, whether fee or expense; reverse the statement to unwind it.

### Contact lifecycle and audit

Contact merge moves receipts, authorizations, statements and encrypted bank details to the target client within the existing merge transaction. It refuses with 422 while the source has invoices, case-fee agreements, fee events or reciprocal obligations. LGPD erasure retains receipts, statements and ledger history for their statutory purpose and defers anonymization until the shared finance retention date and while any open or partial title, non-final charge, non-final fee event or client-fund balance remains. Activity metadata contains only ids and kinds; descriptions, clauses, PIX keys and client details are never logged.

The encryption migration for legacy cancellation/reversal reasons and evidence references adds encrypted columns, backfills them and clears the legacy plaintext values in the same update before dropping those columns. After deploying it, operators should run `VACUUM FULL` on the affected finance tables (`finance_titles`, `finance_entries`, `invoices`, `fee_retention_authorizations` and `client_fund_statements`) to reclaim dead tuples that may still contain the former plaintext values.

## Consequences

- Client money is visible as a liability and subledger balance, separate from revenue and firm-owned cash flow.
- An accounting statement is the only supported way to reduce a client's subledger balance; expense title settlement and state changes are atomic with it.
- Bank details are unavailable after a zero-balance final statement and remain encrypted while a balance is outstanding.
- Statement exports honor case access, including sealed-case visibility.
- Proof files and signed authorization files remain text references until Vault #59.

## Accessibility

The pt-BR workflow uses labeled controls, semantic table headers, live net calculations, warning and critical badges, and keyboard-focusable horizontal scroll regions for tables. The statement detail and print views list individual receipts and retained expenses; the print page omits member names and ERP chrome.
