# ADR 0035: Finance core and firm/personal separation

- **Status:** Accepted
- **Issue:** #51
- **Legal decisions:** [Finance legal rules](../domain/finance-legal-rules.md), rules 8, 20 (schema), 21 and 22.
- **Related:** [ADR 0100](0100-closing-a-month.md) (a closed month is read-only)

## Context

The finance and billing issues depend on one firm-scoped source of truth for cash accounts, accounting categories and immutable money movements. Rule 8 also requires different treatment of personal spending for autonomous lawyers (PF) and law firms. This foundation must keep exact integer amounts, expose no bank account numbers or amounts in the activity log, and make cross-firm identifiers unresolvable.

## Decision

### Fiscal profile

`firms` stores `legal_form`, `tax_regime` and `revenue_recognition`. Database checks enforce the supported values, Carnê-Leão only with `autonomo_pf`, and cash recognition for that form. A database trigger applies the rule-21 defaults: Simples Nacional, Lucro Presumido and Carnê-Leão default to cash; Lucro Real defaults to competence. The settings route applies those defaults when the regime changes and marks an explicit recognition choice within the update transaction, so an allowed override equal to the previous setting remains explicit. The route and database both force cash for PF.

### Accounts, categories and entries

`finance_accounts`, `finance_categories`, `finance_entries` and `finance_entry_links` are scoped by `firm_id`. Composite foreign keys protect firm ownership for account, category, membership, reversal and linked contact/case references. CRM links live in the mutable `finance_entry_links` table so contact merge can reassign a link and erasure can remove it without changing an immutable ledger entry. Under LGPD art. 16, I and rule 23, erasure removes CRM links only after the shared finance retention date and when no open or partial title, non-final charge, non-final fee event, or client-funds balance remains; financial records stay retained. A new firm's category list is created by a database trigger; the seed function also repairs missing defaults on existing firms. Default category codes and the reserved transfer nature are immutable. Other categories may be renamed or deactivated; their nature cannot change once used.

Account numbers, entry descriptions and reversal reasons are encrypted with the application key. Account numbers are omitted from serialized data and represented only by `•••• 1234` when at least six digits exist, otherwise by `••••`. Entry descriptions and reversal reasons are decrypted only for authorized finance users. `sealed:rotate-keys` re-wraps account numbers, descriptions and reversal reasons under the same lock protocol. The append-only trigger accepts encrypted-field changes only while the rotation transaction sets its local rotation flag and only when every other field is unchanged. Account rows are deactivated rather than deleted; reactivation is administrator-only and audited. Opening balance plus signed entries is computed in SQL with `NUMERIC` aggregation, then returned to the UI as decimal strings and formatted with `BigInt`.

Entries store positive `BIGINT` cents, direction, movement date, first-of-month competence date, an encrypted description of at most 140 characters, and the creator's firm membership. An optional contact or legal-case link is stored separately. A PostgreSQL trigger rejects every update, delete and truncate, except the narrowly scoped encrypted-field key rotation described above. A correction is a new opposite-direction entry with the same category, account and amount and an encrypted reason of at most 160 characters; a unique constraint allows at most one reversal per original. Rule 22 calls for preserving financial records through the retention period. This ledger makes financial movements append-only beyond that minimum: no finance entry is deleted, and corrections remain visible as new records.

A transfer writes two same-value, opposite-direction entries against different active accounts under the stable `transferencia` category in one transaction. A partial unique index allows only one leg per direction in a group, while deferred database constraint triggers validate the pair at commit, so neither side can be committed alone or share a group with a concurrent transfer. Reversing a transfer writes the second linked pair atomically; the database rejects a transaction that reverses only one leg or mixes an unrelated entry into the reversal group. The transfer group UUID is the stable audit subject. Reversals retain their original category, account and amount, and a unique constraint permits only one reversal per entry.

### Separation and reports

Both the application service and the database trigger block `despesa_pessoal` entries for `sociedade` and `sociedade_unipessoal`. The error directs the user to pró-labore, distribution of profits or advance distribution. For `autonomo_pf`, personal expenses are allowed in management records with a visible warning; the cash-book query excludes them. Changing a firm from PF to a society does not rewrite historical entries, but subsequent personal expense entries are blocked.

The balance of an account is what it holds at the end of today (São Paulo). An entry dated later is accepted, appears in the forecast (ADR 0040) and changes the balance on its day (#519). `accounts.csv` follows the same rule.

A person cannot book money out on a category of income by accident: the entry form and the entry from a bank line refuse it unless the person confirms that income is given back (`income_refund`), because it lowers the revenue and the estimated taxes. Reversals are booked by the system on the category of the entry they undo and do not ask (#519).

The admin-only Livro-Caixa page and CSV use movement date (cash basis), aggregate entries by category and direction, return integer cents, and exclude transfers, third-party liabilities and personal spending. The page shows receipt and payment totals plus category rows. The broader regular bookkeeping export and other accounting reports remain in follow-up issue #50.

### Access, audit and UI

`finance.view` and `finance.manage` are granted to the Administrator profile only by default. Every finance route authenticates and authorizes before resolving each supplied id against the firm, one by one; a foreign id returns 404 before validating remaining fields. The Livro-Caixa authorizes before parsing filters. Linked case visibility reuses the existing case policy and sealed-case view logging. When a viewer cannot see a linked case, the page replaces its case reference, entry description and reversal reason with “Processo restrito”, without exposing a case id, number or description through page props. The Livro-Caixa CSV contains aggregates only. Finance pages use encrypted Inertia history and `private, no-store`. The activity log is written in the same transaction as account, category, fiscal-setting and ledger writes; it records ids and kinds only, excluding amounts, descriptions and bank details.

CSV output prefixes text cells beginning with `=`, `+`, `-`, `@`, tab or carriage return with a single quote before CSV escaping, preventing spreadsheet formula injection. Numeric money fields are decimal strings, never floating-point values.

### Concurrency and lock order

The insert trigger and service take shared locks in this order: firm finance settings (`firms`), category, account or accounts in ascending id order, then entry rows. Legal-form and tax-regime changes take an exclusive lock on the firm row. Category-nature changes take exclusive locks on the same firm row followed by the category row. Title settlement, title-settlement undo and provider-receipt settlement take the exclusive firm lock before acquiring title or settlement locks, so they do not upgrade a shared firm lock later in the transaction. This serializes a category or fiscal-profile change against entry creation, preventing both conflicting operations from committing. A direct SQL category update can hold its tuple lock before its trigger requests the firm lock; PostgreSQL aborts a deadlock participant, so no conflicting changes both commit.

The fiscal settings are on the page "Configurações fiscais" (ADR 0072). The pt-BR Financeiro UI provides accounts, categories, entries and their filters, one-time entry reversal, paired account transfers and Livro-Caixa CSV export. Entry descriptions warn that the accountant may see them. Tables scroll in their own containers on narrow screens, with labels and associated validation messages.

## Consequences

- Exact cents are used throughout the ledger and SQL balance calculation; no floating-point amount type is introduced, and large amounts are transported as decimal strings.
- The append-only trigger is stronger than the rule-22 minimum retention requirement and prevents direct SQL deletion or alteration of movements.
- A correction is auditable but does not erase the original entry.
- Autonomous personal expenses remain visible in management, while the Livro-Caixa never includes them.
- Later billing issues can build on the shared ledger and add accrual reports, tax documents and third-party subledgers without changing this core model.

## Accessibility

The page provides responsive scroll containers and accessible labels and errors. Axe/WCAG results for the rendered finance pages are recorded in the pull request.
