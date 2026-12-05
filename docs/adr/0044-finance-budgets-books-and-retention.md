# ADR 0044: Finance budgets, books, accountant export and retention

- **Status:** Accepted
- **Issue:** #50
- **Related decisions:** [Finance core](0035-finance-core.md), [Payables and receivables](0037-finance-payables-receivables.md), [Bank reconciliation](0038-bank-reconciliation.md), [Consolidated invoicing](0039-consolidated-invoicing.md), [Cash flow](0040-finance-cash-flow-and-collection.md), [Case expenses](0041-case-expenses-and-reimbursements.md), [Finance legal rules](../domain/finance-legal-rules.md), rules 8 and 20–23.

## Context

The ledger, titles, settlements, invoices and case expenses already provide the source data for annual budgeting, legal books, accountant handoff and document-retention settings. This issue adds those reports without introducing a second ledger or client-funds subledger. All tenant data remains scoped by `firm_id` and all amounts remain integer cents.

## Decisions

### Budgets and budget-versus-actual

`finance_budgets` stores one budget per firm and year. `finance_budget_lines` stores non-negative integer planned cents for a category and each month. A save upserts lines but never deletes budget history. The prior year can be copied to the following year with an optional signed adjustment in basis points. Each line rounds half-up to cents using integer arithmetic.

The report compares monthly, quarterly and annual planned cents with ledger movements. For a cash recognition firm, it groups on movement date; for competence recognition, it groups on the competence month. Expenses are shown as positive spend against a non-negative plan. Transfers, `passivo_terceiros` and personal expenses are excluded from the variance; an autonomous lawyer sees personal spending separately in management. Variance is actual minus planned, in cents and basis points. A zero plan has no basis-point variance.

### Legal books

The Financeiro books page requires `finance.view` and shows the active revenue-recognition basis. Firms and sociedades unipessoais can read the existing Livro-Caixa and see receipts and expenses grouped on both cash and competence bases. The withholding report uses issued month, payer and invoice number and excludes cancelled invoices. Each report excludes transfers and third-party liabilities; personal spending is excluded from the accountant-facing books.

An `autonomo_pf` firm has cash recognition locked by ADR 0035. Its monthly Carnê-Leão view groups receipts by PF/PJ payer classification, shows practice expenses only, and summarizes the year. Personal expenses never enter this book. The UI warns that only expenses indispensable to the practice are deductible and displays management-only personal expenses separately.

The interface includes this informational note: sociedades simples are not literally subject to Civil Code art. 1.179, while bookkeeping remains necessary in tax practice under rule 20.

The books page and `third_party_subledger.csv` use the open client-funds balances from #134 as a separate `passivo_terceiros` liability. The projection is grouped by client and case, masks sealed references, and combines balances for cases the viewer cannot access. These balances are not revenue and never enter the Carnê-Leão. This ADR does not create another ledger or subledger.

### Accountant export

The export page is administrator-only and accepts a month range. There is no ZIP library in the existing `Cargo.lock`, so CSVs and the pt-BR `README.txt` are downloaded individually, with no dependency added. The file set is ledger entries, accounts, categories, titles, settlements, invoices, withholding, expenses, budget-versus-actual, and the current open third-party liability subledger.

CSV text fields are quoted and formula-prefixed with an apostrophe when needed. Monetary values are integer cents and the README documents every column. Sealed-case ledger and title descriptions and references are replaced with `Processo restrito`. Expense exports carry only a receipt reference and count; receipt bytes are never exported. Each export download is audited in its own transaction with the file kind and selected period only. Downloads use `private, no-store`.

The `budget_actual.csv` includes the active `revenue_recognition` value so the accountant can distinguish cash from competence actuals.

### Retention

`retention_until(issued_on)` returns 31 December of `year(issued_on) + 5`. For example, a document issued on 15/04/2027 is kept through 31/12/2032. The firm flag for an open tax proceeding requires a note; the note is encrypted at rest and re-encrypted by `sealed:rotate-keys`. Its update is audited without copying the note into activity metadata. While the flag is true, the receipt service/database trigger and draft-invoice service/database triggers refuse deletion.

The #44 receipt exception is deliberately narrow: a receipt can be deleted while its expense is `registrada`, unpaid, and unreferenced only in the first 24 hours. The expense must have no payment-entry link, title link, settlement allocation, opposing-party reimbursement, or ledger evidence. The 24-hour window and the retention cutoff are evaluated in `America/Sao_Paulo`. The service takes a shared lock on the firm row before locking the expense and receipt rows, so a tax hold that commits first is observed and a deletion that holds the shared lock first completes before the hold can be set. Otherwise deletion remains blocked through 31 December of the fifth year after issuance. The database trigger enforces the same rule.

Receipt object removal uses a transactional outbox. The receipt metadata is deleted and its storage key is inserted into `case_expense_receipt_deletion_outbox` in the same transaction; storage failures leave a leased, retryable tombstone. `finance:retry-receipt-deletions` runs daily and retries pending objects with backoff. Upload cleanup failures also enter the outbox, so a storage failure does not silently orphan an object.

The following finance evidence remains append-only or otherwise retained: `finance_entries` (reversals append a new entry), `finance_title_settlements` (undo links a reversal), invoices after emission and their items, draft invoices and items while a tax proceeding is open, `case_expenses`, receipt metadata outside the explicit deletion exception, case-expense payment links, opponent-reimbursement rows, settlement allocations, bank statement imports and lines, and reconciliation match history. Titles and budgets cannot be deleted; accounts and categories are deactivated rather than deleted. The receipt deletion outbox stores only firm id and opaque storage key plus retry state until object removal succeeds. These controls retain records beyond the five-year minimum where appropriate.

For each client, the retention page displays the later of (a) 31 December of the fifth year after the year containing the last invoice or payment, and (b) five years after a recorded `contract_mandate_ended_on`. This is informational only; no automatic purge is implemented (`TODO(M7)`).

## Consequences

- Books and budgets are projections of existing records; there is no parallel accounting ledger.
- The accountant receives formula-safe CSVs individually until a ZIP dependency is adopted. The client-funds CSV reports the current liability balance independently of the selected book period.
- Receipt correction is available only in a short, unreferenced window; later removal follows rule 22 and is suspended during a recorded tax proceeding.
- Client-funds reporting stays with #134, and client-record purge automation stays with M7.

## Accessibility

Budget inputs use a semantic category-by-month table. The table and report grids scroll inside named keyboard-focusable regions on narrow screens. Inputs have explicit accessible names. Tables keep scoped headers and captions.

Modern Web Guidance's responsive-table and accessibility practices informed the responsive grid. T3 preview automation was unavailable in this environment, so no browser axe result is claimed.
