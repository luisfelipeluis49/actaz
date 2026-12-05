# ADR 0041: Case expenses and reimbursements

- **Status:** Accepted
- **Issue:** #44
- **Related decisions:** [Finance core](0035-finance-core.md), [Payables and receivables](0037-finance-payables-receivables.md), [Finance legal rules](../domain/finance-legal-rules.md), rules 8–10, 17 and 22.

## Context

Case-related costs need a retained record, receipt evidence, and a safe path to recover costs from a client or the opposing party. These operations must reuse the firm-scoped append-only ledger and receivable title service, preserve the distinction between firm money and client money, and hide restricted case details.

## Decision

### Expense records and receipts

`case_expenses` stores the required firm and legal-case references, incurred date, positive integer cents, category, encrypted description and optional encrypted supplier, reimbursable flag, paid date, funding state, status, creator and optional encrypted cancellation reason. Funding states are `paga_pelo_cliente`, `adiantada_escritorio_pendente` and `adiantada_escritorio_ja_reembolsada`; statuses are `registrada`, `em_reembolso`, `reembolsada` and `cancelada`. Updates are allowed only while registered. Cancellation retains the record and encrypted reason. A database trigger blocks expense deletion and restricts state transitions to the service.

`case_expense_receipts` accepts PDF, JPEG and PNG files up to 10 MiB. The service validates magic bytes, then writes a random object name under the firm and expense path on the dedicated, unmounted `case_expense_receipts` disk at `storage/app/private/case-expense-receipts`. It never uses `FILESYSTEM_DISK` or the public disk. Each object is encrypted with AES-256-GCM under a fresh random per-file data key; `data_key_encrypted` wraps that key with the application key. The database stores SHA-256, original byte length, MIME type, and an encrypted original filename. `sealed:rotate-keys` rewraps old data keys without rewriting receipt ciphertext, and rotates encrypted names separately. Receipt metadata is immutable; SQL permits deletion only while the expense is `registrada` and blocks `TRUNCATE`. Downloads require `expense.log` and visible case access, use a sanitized original name with an RFC 5987 UTF-8 filename, and return attachments with `nosniff` and `private, no-store`. There is no public URL. **TODO(#59):** migrate receipt objects and metadata into the Vault.

Expense descriptions, supplier names and original receipt filenames participate in `sealed:rotate-keys`. Expense pages encrypt Inertia history and use `private, no-store`. When a member cannot see a linked case, the page masks its case reference, description and contact and omits the case id and receipt details as “Processo restrito”. Hidden or cross-firm cases and receipt, expense, account, category and contact ids return 404.

`expense.log` is granted to Administrator, AutonomousLawyer, SupervisedLawyer and Collaborator. It permits registering expenses and accessing their case-scoped history for members who can view the case. `finance.manage` is required for ledger entries, reimbursement requests and opposing-party receipts. A member who can view firm finance but cannot view a linked case receives the restricted-case mask.

### Ledger entries and receivable titles

An optional firm payment creates a `saida` entry through the finance service in the same transaction. It requires an active account, links the derived case and client, uses the paid date for cash movement, and uses the incurred month as competence. A correction to a payment-linked expense reverses the old append-only entry and creates a replacement where needed; cancellation reverses the active payment entry with the generic description `Estorno de despesa`. The cancellation reason remains encrypted on the expense and is not copied into the ledger. Both operations use the finance reversal service and require `finance.manage` when they affect a ledger entry.

A reimbursement request selects reimbursable, registered, office-advanced expenses for exactly one client. It fails with a 422 listing every selected expense id without receipts and creates no title. The service creates one `receber` title through the #47 title service, using the existing `reembolso_despesas` revenue category and a generic description of the form `Reembolso de despesas — Ref. MM/AAAA`; the title links to the client and does not disclose case details. Each expense has an immutable share row on the title. #47 settlement hooks record each settlement's per-expense allocation in the same transaction, applying client settlements to the oldest expense first (`incurred_on`, then expense id). A title cancellation marks its expense links inactive but preserves them as history and returns the expenses to `registrada`, allowing rebilling. A title reaching `quitado` marks its active linked expenses `reembolsada` and pending office advances `adiantada_escritorio_ja_reembolsada`; undoing a settlement that reopens a title restores the expense to `em_reembolso` and the pending funding state.

When the opposing party reimburses an office advance with an open client title, the finance settlement service records up to that expense's unpaid share against the title and records the matching expense allocation. The client's remaining title balance is reduced by that same amount. If the opposing party pays before a title exists, the firm share is recorded as revenue and later client billing excludes that share. Any amount beyond the expense's unpaid firm share is client money and is recorded as `entrada` in `valores_terceiros` (`passivo_terceiros`), never revenue. A fully reimbursed expense becomes `adiantada_escritorio_ja_reembolsada` and is not billed to the client. Reversed opposing-party ledger entries are excluded from expense totals, future reimbursement requests, the #45 invoice queue and active title allocation balances.

If the expense was paid by the client or was already reimbursed by the opposing party, money received from the opposing party is recorded through the #134 client-fund receipt service in the `valores_terceiros` `passivo_terceiros` category, never as revenue. Its client subledger and immutable prestação-de-contas workflow own the later balance reduction and any expense retention; when an expense has a reimbursement title, the statement settles it through #47, otherwise #44 marks it reimbursed in the same transaction. The expense service exposes `list_unbilled_reimbursable(firm_id, contact_id)` with the remaining client-billable cents for #45 invoice assembly. **TODO(#45):** wire that queue into the invoice builder.

### #145 Invoice reimbursements

The #45 invoice queue uses `list_unbilled_reimbursable` per client. An expense is reserved on its `case_expenses.invoice_id` while a draft exists; the finance firm lock and ascending expense row locks serialize reservation against a reimbursement-title request. Database checks require the invoice client to match the case client, an office advance still pending, at least one receipt, and no active reimbursement title. A missing receipt blocks draft creation and emission rechecks receipts. Removing a draft line, deleting the draft or canceling the invoice clears the reservation. Case expense edits, cancellation, receipt deletion and separate reimbursement requests cannot race a draft reservation.

An invoice expense line stores only the generic description `Reembolso de despesas` and the remaining billable cents. Sealed or inaccessible cases are shown as `Processo restrito`; invoice descriptions and receivable descriptions contain no case number, party or case subject. At emission, expenses receive shares on a separate `reembolso_despesas` receivable title, while fee items remain under the invoice's selected fee category. This keeps reimbursement shares out of fee revenue and applies withholding only to fee gross. The regular #44 settlement and cancellation hooks update expense states and allocations for that invoice reimbursement title.

An active #134 client-fund statement expense allocation is mutually exclusive with invoice billing. An expense reserved on a live invoice draft or issued invoice cannot be retained in a statement, and an expense allocated to a statement without a statement reversal cannot be reserved on an invoice. Both workflows use the same outstanding client-billable cents after opposing-party allocations, and lock the title or statement context before locking expenses in ascending id order. The database enforces both directions so direct SQL and concurrent requests cannot bypass the rule.

Reimbursement titles are ordinary #47 receivables and receive #48's default legal charge configuration and collection reminders. The charge engine starts from the title's `due_on`, so IPCA correction and legal interest begin on the selected reimbursement due date; interest is never charged before that date. The expense `paid_on` date remains stored for traceability and later charge policy changes.

### Audit and concurrency

Expense, receipt, reimbursement and ledger writes are atomic and append activity-log events in the same transaction. Metadata contains ids and kinds only, never amounts, descriptions, suppliers, receipt names or reasons. Authorized downloads of sealed-case receipts also write the sealed-case view log. Receipts and expense history are retained after reimbursement; receipt deletion is available only while an expense is still `registrada`.

Expense edits and cancellations lock the expense first and then re-check whether an active payment entry exists before requiring `finance.manage`; this prevents a stale pre-lock snapshot from skipping authorization. Reimbursement requests lock selected expenses in ascending id order before creating a title. Opposing-party receipts lock the expense and use its unpaid allocation share before calling the #47 settlement helper. #47 invokes expense allocation and lifecycle synchronization in the same transaction for title settlement, cancellation and undo. Finance transaction helpers create titles, ledger entries and settlements without opening nested transactions. Expense lists use 100-row pages with deterministic date/id ordering; visibility is filtered before client and other filters, while `one()` resolves any firm-scoped expense by id without a list cap.

## Consequences

- Expenses remain separate from cash until the optional ledger entry is created; exact cents are used throughout.
- An open reimbursement title and any opposing-party payment share #47 settlements and per-expense allocations, so the same expense share cannot charge a client twice.
- Encrypted receipt objects remain on the dedicated private local disk until the Vault migration.
- Boleto/PIX and invoice assembly remain owned by #46 and #45. Reimbursement titles use #48's standard charge and reminder behavior from their due date.
- There is no CSV export for expenses in this issue.

## Accessibility

The pt-BR page uses labeled controls, semantic table headers and a keyboard-focusable horizontal scroll region so the table stays inside its container on mobile. The page shows missing-receipt ids in the reimbursement validation message.
