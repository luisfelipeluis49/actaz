# ADR 0041: Case expenses and reimbursements

- **Status:** Accepted
- **Issue:** #44
- **Related decisions:** [Finance core](0035-finance-core.md), [Payables and receivables](0037-finance-payables-receivables.md), [Finance legal rules](../domain/finance-legal-rules.md), rules 8–10, 17 and 22.

## Context

Case-related costs need a retained record, receipt evidence, and a safe path to recover costs from a client or the opposing party. These operations must reuse the firm-scoped append-only ledger and receivable title service, preserve the distinction between firm money and client money, and hide restricted case details.

## Decision

### Expense records and receipts

`case_expenses` stores the required firm and legal-case references, incurred date, positive integer cents, category, encrypted description and optional encrypted supplier, reimbursable flag, paid date, funding state, status, creator and optional cancellation reason. Funding states are `paga_pelo_cliente`, `adiantada_escritorio_pendente` and `adiantada_escritorio_ja_reembolsada`; statuses are `registrada`, `em_reembolso`, `reembolsada` and `cancelada`. Updates are allowed only while registered. Cancellation retains the record and reason. A database trigger blocks expense deletion and restricts state transitions to the service.

`case_expense_receipts` accepts PDF, JPEG and PNG files up to 10 MiB. The service checks the file signature, stores each file with a random name under the firm and expense path on the framework's private disk, and records SHA-256, byte length, MIME type and an encrypted original filename. Receipt metadata cannot be changed; the database blocks receipt deletion once reimbursement starts. Downloads require `expense.log` and visible case access, return attachments with `nosniff` and `private, no-store`, and never serve from a public path. **TODO(#59):** migrate receipt storage into the Vault.

Expense descriptions, supplier names and original receipt filenames participate in `sealed:rotate-keys`. Expense pages encrypt Inertia history and use `private, no-store`. When a member cannot see a linked case, the page masks its case reference, description and contact and omits the case id and receipt details as “Processo restrito”. Hidden or cross-firm cases and receipt, expense, account, category and contact ids return 404.

`expense.log` is granted to Administrator, AutonomousLawyer, SupervisedLawyer and Collaborator. It permits registering expenses and accessing their case-scoped history for members who can view the case. `finance.manage` is required for ledger entries, reimbursement requests and opposing-party receipts. A member who can view firm finance but cannot view a linked case receives the restricted-case mask.

### Ledger entries and receivable titles

An optional firm payment creates a `saida` entry through the finance service in the same transaction. It requires an active account, links the derived case and client, uses the paid date for cash movement, and uses the incurred month as competence. A correction to a payment-linked expense reverses the old append-only entry and creates a replacement where needed; cancellation reverses the active payment entry. Both operations use the finance reversal service and require `finance.manage` when they affect a ledger entry.

A reimbursement request selects reimbursable, registered, office-advanced expenses for exactly one client. It fails with a 422 listing selected expense ids without receipts. The service creates one `receber` title through the #47 title service, using the existing `reembolso_despesas` revenue category and a generic description of the form `Reembolso de despesas — Ref. MM/AAAA`; the title links to the client and does not disclose case details. Expenses become `em_reembolso`. A database trigger moves linked expenses to `reembolsada` when the title reaches `quitado`, and moves pending office advances to `adiantada_escritorio_ja_reembolsada`.

When the opposing party reimburses an office advance with an open client title, the finance settlement service records the receipt against that title and its normal status trigger reduces or closes the client's balance. If the opposing party pays before a title exists, each receipt is recorded as firm revenue; the later client title uses only the expense amount not already reimbursed by the opposing party. A fully reimbursed expense becomes `adiantada_escritorio_ja_reembolsada` and is not billed to the client. This also handles partial opposing-party payments without charging the client twice.

If the expense was paid by the client or was already reimbursed by the opposing party, money received from the opposing party is recorded in the `valores_terceiros` `passivo_terceiros` category, never as revenue. **TODO(#134):** add the client-fund pass-on and prestação-de-contas workflow. The expense service exposes `list_unbilled_reimbursable(firm_id, contact_id)` with the remaining client-billable cents for #45 invoice assembly. **TODO(#45):** wire that queue into the invoice builder.

The `paid_on` date is retained for future charges. **TODO(#48):** apply IPCA from the expense payment date and legal interest only from the reimbursement title's due date; no charges are calculated here.

### Audit and concurrency

Expense, receipt, reimbursement and ledger writes are atomic and append activity-log events in the same transaction. Metadata contains ids and kinds only, never amounts, descriptions, suppliers, receipt names or reasons. Receipts and expense history are retained; there is no hard-delete path.

Transactions follow ADR 0035's finance lock order: firm settings, categories, accounts in ascending id order, then financial rows. Opposing-party settlement locks the title before the expense so the #47 title status trigger can safely update that expense. Reimbursement requests lock the firm and selected expenses in ascending id order before creating the title. Reusable finance transaction helpers create titles, ledger entries and settlements without opening nested transactions.

## Consequences

- Expenses remain separate from cash until the optional ledger entry is created; exact cents are used throughout.
- An open reimbursement title and any opposing-party payment share the #47 settlement history, so both sources cannot charge a client twice.
- Receipts remain available on the private local disk until the Vault migration.
- Boleto/PIX, invoices and automated collection charges remain owned by #46, #45 and #48.
- There is no CSV export for expenses in this issue.

## Accessibility

The pt-BR page uses labeled controls, semantic table headers and a keyboard-focusable horizontal scroll region so the table stays inside its container on mobile. The page shows missing-receipt ids in the reimbursement validation message.
