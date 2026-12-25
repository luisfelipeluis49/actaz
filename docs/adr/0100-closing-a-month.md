# ADR 0100: closing a month

- **Status:** Accepted
- **Date:** 2026-12-25
- **Issue:** [#519](https://github.com/luisfelipeluis49/actaz/issues/519)
- **Related:** [ADR 0035](0035-finance-core.md) (ledger), [ADR 0038](0038-bank-reconciliation.md),
  [ADR 0044](0044-finance-budgets-books-and-retention.md) (books), [ADR 0072](0072-taxes.md) (tax estimate)

## Context

"Conferido" (ADR 0072) stores what a person saw of the tax estimate, but nothing stopped a later entry, a cancelled
title or a new tax rate from changing that month. A firm that sent June to its accountant could not trust June again.

## Decision

### What closing does

- `finance_month_closures` has one row per closing: firm, month, who and when, and later who reopened it, when and why
  (the reason is encrypted). A partial unique index allows one active closing per firm and month. A trigger keeps the
  rows: nobody deletes one, and one is reopened once. Closing again makes a new row.
- Only a month that has ended (São Paulo) can be closed. Months close one by one. An earlier month that is still open is
  a notice and not a refusal. A change there still moves the opening balance, the twelve months of revenue of the Simples
  (RBT12) and the quarterly limit of the Lucro Presumido, which the page says before closing.
- Closing asks for `finance.manage`, and for `impostos.gerir` too when the firm has a tax regime, because the estimate is
  closed with it. Only an **administrator** reopens, with a reason.
- Both acts are in the activity log (`finance.month.closed`, `finance.month.reopened`) with the month and without the
  reason.
- The page is "Fechamento do mês" (`/erp/financeiro/fechamento`), in the finance menu, so a self-employed lawyer, who
  has no tax page, reaches it too.

### The result

The closing stores the basis (cash or accrual), the income and the expense of the month, and the page shows these for a
closed month. The books calculate from the ledger, which no longer changes, but on the basis that the firm uses now: a
firm that changes from cash to accrual sees another result for the same entries there. So the closing is the record of
what the person saw.

For a self-employed lawyer the closing also stores who paid (`payer_split`: people, companies, not classified). That
follows the documents of the contacts, which may be corrected later. The books show the stored split for a closed month,
and so does their yearly summary.

### The tax estimate

Closing computes the figures again in its transaction and refuses when they differ from what the person saw. A calculated
month becomes a `tax_period_confirmations` row (or uses the last one, when equal), and the closing points to it. A month
that ActaZ does not calculate keeps its computation on the closing itself; a self-employed lawyer has none, and a regime
chosen later does not give the closed month one: the tax page and the CSV say that there was no estimate. While the month
is closed, the tax page and its CSV show this stored estimate, so a new rate or regime does not change it, and
"Conferir" is refused. It stays an estimate: closing sends nothing to a tax authority.

### What a closed month refuses, for everybody

| Write | Rule |
| --- | --- |
| Entry, transfer, reversal | `occurred_on` in a closed month is refused. `competence_month` too, except for the payment of a title: the accrual basis recognizes the title, not its payment, so a bill of June can be paid in July. |
| Title | New, cancelled, or with another amount, kind, category or month: refused when the competence month is closed. Titles of clients' money (`passivo_terceiros`) are outside the books and are not checked. Due date, reminders and description stay free. |
| Invoice | Issue, and an invoice that is stored as issued at once: refused when the competence or the issue date is in a closed month. Cancellation: the same two months, because the fee is in the first and the withheld taxes are in the second. A draft is in no figure. The number of an NFS-e may still be recorded. |
| Case expense | A change that needs another entry in a closed month is refused at the date of payment. Cancelling reverses the entry today, with the reference. |
| Clients' money | Receipt, statement and reversal dated in a closed month are refused at the date. The real day goes to the description, the reference of the proof or the reason. What the opponent pays back is refused at its date too. |
| Bank reconciliation | A pending line may still be matched, which changes no figure. What was reconciled, ignored or restored stays. Only the match with an entry of an open month, or with a late correction, can be undone, because it changes no figure of the closed month. An import that spans a closed month keeps all its lines. |
| Bank account | An opening balance dated in a closed month is refused. |

### Late corrections

- An entry may name the closed month that it corrects (`corrects_month`). Its own dates are in an open month, and only a
  closed month can be named.
- The reversal of an entry of a closed month is dated in an open month and gets the reference by itself.
- A reconciled entry of a closed month can be reversed, although its match stays: the money did pass through the bank. While
  the month of the bank line is open, the match is undone first, as before (ADR 0038).
- A line of a closed month also suggests the later entries with its amount and direction, those that correct its month
  first, and a payment by the day that the provider told. "Lançar" warns when there is one, so the same money is not booked
  twice.
- What ActaZ books from another record (reimbursement, fee event, line of a statement, fee of the payment provider) goes
  to the open month with the reference when its own month is closed.
- To cancel an invoice or a title of a closed month, an administrator reopens the month. ActaZ books no negative invoice
  in another month. `TODO(legal)`: whether the accountant would accept such a correction for the taxes.

### Where it is enforced

- **Triggers** on `finance_entries`, `finance_titles`, `invoices`, `bank_statement_lines`,
  `bank_reconciliation_matches` and `finance_accounts` are the last line for every path, also for one that is written
  later. They look only at the columns that change a figure, so key rotation, contact merge, member removal and the
  automatic status of a title pass. The rule about the competence of an entry is a deferred constraint trigger, because a
  settlement is stored after its entry.
- **Services** check first, and answer in Portuguese at the field of the form with the way out.
- **Order:** closing takes `FOR UPDATE` on the firm, then on its tax profile. Every checked write holds at least
  `FOR KEY SHARE` on the firm before it reads the closings. So a write is in the figures that are closed, or it sees the
  closing. A write that needs `FOR UPDATE` on the firm takes it before this check, so two writes do not wait for each
  other.

### Jobs

The job of the payment webhooks books money. A payment whose date is in a closed month is booked today, and
`finance_charge_settlements.provider_paid_on` keeps the real date, which the history of the title and `settlements.csv`
show. One closed month does not stop the other payments of the firm.

### Personal data

The table has the user ids of who closed and reopened. Member removal puts the pseudonym of ADR 0019 in their place.
`sealed:rotate-keys` encrypts the reasons again.

## Consequences

- The figures of a month that was sent to the accountant stay as they were, and a correction says what it corrects.
- A new write path to the ledger works without a change here: at worst its user sees a refusal of the database. A path
  that a job runs must choose the open month itself (`booking_day_tx`, `booking_month_tx`).
- What was changed while a month was open again is in the activity log, entry by entry, and not in the closing.
