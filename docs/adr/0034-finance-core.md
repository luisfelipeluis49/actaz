# ADR 0034: Finance core and firm/personal separation

- **Status:** Accepted
- **Issue:** #51
- **Legal decisions:** [Finance legal rules](../domain/finance-legal-rules.md), rules 8, 20 (schema), 21 and 22.

## Context

The finance and billing issues depend on one firm-scoped source of truth for cash accounts, accounting categories and immutable money movements. Rule 8 also requires different treatment of personal spending for autonomous lawyers (PF) and law firms. This foundation must keep exact integer amounts, expose no bank account numbers or amounts in the activity log, and make cross-firm identifiers unresolvable.

## Decision

### Fiscal profile

`firms` stores `legal_form`, `tax_regime` and `revenue_recognition`. Database checks enforce the supported values, Carnê-Leão only with `autonomo_pf`, and cash recognition for that form. A database trigger applies the rule-21 defaults: Simples Nacional, Lucro Presumido and Carnê-Leão default to cash; Lucro Real defaults to competence. The settings route also blocks an autonomous lawyer from selecting competence.

### Accounts, categories and entries

`finance_accounts`, `finance_categories` and `finance_entries` are scoped by `firm_id`. Composite foreign keys protect firm ownership for account, category, membership and reversal references. Contact and process ids retain their primary-key foreign keys; the entry trigger also checks those records belong to the entry's firm. A new firm's category list is created by a database trigger, and existing firms are backfilled. The category code remains stable while administrators may rename and deactivate a category. The database rejects changing a category's nature once it has ledger entries.

Account numbers are encrypted with the application key, omitted from serialized data, and represented in the UI only by their last four digits. `sealed:rotate-keys` re-wraps old account-number ciphertexts after key rotation. Account rows are deactivated rather than deleted. Opening balance plus signed entries is computed in SQL with integer cents.

Entries store positive `BIGINT` cents, direction, movement date, first-of-month competence date, a plain description of at most 140 characters, optional same-firm contact/process links and the creator's firm membership. A PostgreSQL trigger rejects every update, delete and truncate. A correction is a new opposite-direction entry with the same amount and a reason; a unique constraint allows at most one reversal per original. Rule 22 calls for preserving financial records through the retention period. This ledger makes financial movements append-only beyond that minimum: no finance entry is deleted, and corrections remain visible as new records.

A transfer writes two same-value, opposite-direction entries against different accounts under the stable `transferencia` category in one transaction. A deferred database constraint trigger validates the pair at commit, and the transfer service forces that constraint before it returns, so neither side can be committed alone. Reversing either side creates a second linked pair of opposite entries atomically; both originals are marked as reversed, and another reversal is rejected.

### Separation and reports

Both the application service and the database trigger block `despesa_pessoal` entries for `sociedade` and `sociedade_unipessoal`. The error directs the user to pró-labore, distribution of profits or advance distribution. For `autonomo_pf`, personal expenses are allowed in management records with a visible warning; the cash-book query excludes them. Changing a firm from PF to a society does not rewrite historical entries, but subsequent personal expense entries are blocked.

The admin-only Livro-Caixa page and CSV use movement date (cash basis), aggregate entries by category and direction, return integer cents, and exclude transfers, third-party liabilities and personal spending. The page shows receipt and payment totals plus category rows. The broader regular bookkeeping export and other accounting reports remain in follow-up issue #50.

### Access, audit and UI

`finance.view` and `finance.manage` are granted to the Administrator profile only by default. Every finance route checks its matching permission; the Livro-Caixa routes also check that the active profile is Administrator. Resource ids in paths and linked ids in request bodies are scoped to the resolved firm before full body validation, returning 404 across firms. Finance pages use encrypted Inertia history and `private, no-store`. The activity log records resource ids and kinds only; it excludes amounts, descriptions and bank details.

The pt-BR Financeiro UI provides fiscal settings, accounts, categories, entries and their filters, one-time entry reversal, paired account transfers and Livro-Caixa CSV export. Entry descriptions warn that the accountant may see them. Tables scroll in their own containers on narrow screens, with labels and associated validation messages.

## Consequences

- Exact cents are used throughout the ledger and SQL balance calculation; no floating-point amount type is introduced.
- The append-only trigger is stronger than the rule-22 minimum retention requirement and prevents direct SQL deletion or alteration of movements.
- A correction is auditable but does not erase the original entry.
- Autonomous personal expenses remain visible in management, while the Livro-Caixa never includes them.
- Later billing issues can build on the shared ledger and add accrual reports, tax documents and third-party subledgers without changing this core model.

## Accessibility

The page provides responsive scroll containers and accessible labels and errors. Axe/WCAG results for the rendered finance pages are recorded in the pull request.
