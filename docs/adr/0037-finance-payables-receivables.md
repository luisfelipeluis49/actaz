# ADR 0037: Accounts payable and receivable titles

- **Status:** Accepted
- **Issue:** #47
- **Legal decisions:** [Finance legal rules](../domain/finance-legal-rules.md), especially rules 8, 20, 22 and 23.

## Context

The finance ledger records cash movements. The firm also needs a firm-scoped register of amounts due, partial payments, cancellations and payment history, without treating an open title as cash or changing the append-only ledger model.

## Decision

### Titles and installments

`finance_titles` stores each payable (`pagar`) or receivable (`receber`) separately, including its compatible category, optional active default account, encrypted description, optional document number, issue and due dates, competence month, original positive integer cents, creator membership, and status. Optional contact and legal-case references live in `finance_title_links`; this mutable link table lets CRM contact merge reassign references and erasure remove the CRM-only link while retaining the title. Contact erasure waits for the shared finance retention date and for open or partial titles, non-final charges, non-final fee events and client-funds balances to clear. Finance case visibility and sealed-case view logging apply to lists and CSVs. Viewers without case access see “Processo restrito” in place of the description, case reference and contact name.

Installments range from 2 through 60 (or one title without an installment group). They share a group UUID and one-based index/total. The original amount is divided in integer cents, with the remainder assigned to the first installment. Due dates advance monthly by the existing Civil Code art. 132 §3º helper: preserve the day number when it exists, otherwise use the following day.

Categories must be active and match title kind: `receber` uses `receita`; `pagar` uses `despesa`. Transfer, third-party and personal-expense categories are excluded. Receivables cannot book client money to a liability category (rule 6; follow-up #134). The service and database trigger both reject a mismatched category.

### Settlement, status and cancellation

A settlement writes a `finance_entries` row and a `finance_title_settlements` row in one transaction. The ledger entry uses `entrada` for a receivable and `saida` for a payable, the title category and competence, the selected active account, the paid date, and a copy of the title's contact/case links. Its positive amount in cents is principal plus manually entered `acrescimo` minus manually entered `desconto`. No interest or fee is calculated; collection charges and reminders wait for #48, and payment rails wait for #46.

The settlement table records principal, `acrescimo`, `desconto`, paid date, ledger entry, and optional reversal entry. Active principal must not exceed the original amount. The service takes the exclusive firm lock first, then locks the title before checking its active principal; a database trigger takes the same title row lock and repeats the check, serializing concurrent settlements. Settlement creation follows finance core: firm settings, category, account, then title and entry insertion. Settlement undo also locks the firm first, then follows the key-rotation order from ADR 0035: category, account, entry, title, settlement. This keeps settlement and undo consistent with entry and title key rotation.

Status is stored and derived by a database trigger after settlement insertion or reversal: zero active principal is `aberto`, less than the original is `parcial`, and the full amount is `quitado`. `cancelado` is reserved for explicit cancellation. Direct status edits are blocked. A title can be cancelled only with a nonblank reason of at most 160 characters and no active settlements. The reason is encrypted at rest and rotated by `sealed:rotate-keys`; the same transaction appends an audit event with title id and kind. Titles cannot be deleted. Once any settlement exists, direct SQL cannot alter the title amount, kind, firm, or category.

Undoing a settlement writes the normal opposite-direction ledger reversal and marks the settlement with that reversal entry in the same transaction. A settlement created by a payment provider cannot use generic title undo; it must be handled by charge reconciliation. Settlement facts are immutable; the one allowed update is the append-only `reversed_by_entry_id` transition, verified against the ledger reversal. Status is recalculated from the remaining active principal.

### Dates, privacy and exports

Overdue means due before the current date in `America/Sao_Paulo`, while the title is neither `quitado` nor `cancelado`. The date is evaluated at read time through Laravel's controllable clock. No reminder, boleto, PIX, interest, or automatic fee calculation is introduced here.

Descriptions are encrypted at rest and are rewrapped by `sealed:rotate-keys`. Finance pages encrypt Inertia history and return `private, no-store`; the filtered CSV has the same no-store protection. CSV text cells use the existing formula-prefix neutralization before CSV escaping. Money values remain decimal cents strings in props and calculations use `BigInt` in the browser.

The `finance.view` permission reads titles and history; `finance.manage` creates, settles, reverses and cancels. Routes authorize first, resolve supplied firm-scoped identifiers one at a time (including hidden case links), then validate the remaining fields. Cross-firm and inaccessible sealed-case identifiers return 404. Audit events share the title transaction and contain ids and kinds only, never amounts, descriptions, reasons or bank details.

## Consequences

- Open and partially paid titles do not affect account balances; only settlement ledger entries do.
- Partial settlements remain possible, but principal cannot be over-settled even under concurrent requests.
- Reversals stay visible in the append-only ledger and restore the title's derived status.
- The title and settlement history are separate from the ledger while preserving the same cents, tenancy, encryption, case-visibility, CRM-link and audit rules.
- The Financeiro UI provides payable and receivable lists, status/overdue/date/category/contact filters, open/overdue/period totals, installment creation, settlement history, reversal, cancellation, and filtered CSV export.

## Accessibility

Forms associate labels and field errors, use native input controls, and keep the finance table in a keyboard-scrollable overflow region on narrow screens. The table remains semantic at mobile and desktop widths.
