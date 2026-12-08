# ADR 0038: Bank statement reconciliation

- **Status:** Accepted
- **Issue:** #49
- **Related decisions:** [Finance core](0035-finance-core.md), [Finance legal rules](../domain/finance-legal-rules.md), rules 8 and 20–23.

## Context

Firms need to compare imported bank activity with the append-only finance ledger without storing the original bank file or weakening finance-core controls. Reconciliation must preserve statement evidence, exact cents, tenant boundaries, confidentiality, and a reviewable history when a match is undone.

## Decision

### Import format and evidence

Each import belongs to one active finance account. The server accepts OFX 1.x SGML and OFX 2.x XML, and the documented CSV columns `data;descricao;valor` with `DD/MM/AAAA` dates and strict pt-BR money (including negative amounts). Files are limited to 2 MiB and 5,000 transaction lines before persistence. OFX headers, roots, statement aggregates and transaction nesting are validated; dates follow the OFX timestamp grammar, BRL is required, and an included account number must match the saved account's last four digits. OFX numeric amounts accept a leading plus and either decimal separator; SGML Windows-1252 and XML/SGML entities are decoded before identifiers and memos are derived. Parsing rejects overflow, malformed dates, zero amounts, missing OFX transaction identifiers, invalid money, multiple statement accounts, and malformed rows. The uploaded bytes are discarded after processing.

`bank_statement_imports` stores account, statement period, format, line count, optional OFX ledger closing balance and its `DTASOF` date, and creator. `bank_statement_lines` stores posted date, signed nonzero cents, a stable transaction id, encrypted memo, state, and the current ignore reason. CSV ids are SHA-256 hashes of date, signed amount, the full normalized description, and its occurrence index among identical rows in that file; only the stored memo is truncated. A firm/account/transaction unique key makes re-import idempotent; duplicates are skipped and counted. Memos are truncated on a character boundary at 255 characters and re-encrypted by `sealed:rotate-keys`.

### Matching and ledger changes

Read-only suggestions use the same account, exact signed direction and amount, a date distance of at most three days, and ledger entries that are neither matched nor reversed. They are ranked by date distance.

An active match is one statement line to one finance entry. Partial unique indexes enforce one active match per line and entry; a database trigger enforces the same firm/account, exact amount and direction, a pending statement line, and an unreversed ledger entry. The match history is append-only: unmatching records who and when and returns the line to pending. Reversal is refused by the finance service and by a database trigger until the active match has been undone.

Creating an entry from a line uses the existing finance entry service within the same transaction. It takes amount, direction, and movement date from the line, uses the memo as the default description, and requires a category. The service rejects third-party funds, sucumbência revenue and liability categories reserved for linked workflows with HTTP 422, alongside the standard personal-expense block and finance-core rules. Ignore requires a reason of at most 160 characters and can be undone.

Confirm and create-from-line transactions follow the finance-core lock order: firm settings, category, account, ledger entries, then statement line. The unique indexes serialize competing confirmations.

### Summary, access, and audit

The account/period summary shows ledger balance through the period end, plus the statement closing balance, its `DTASOF` date, the ledger balance at that exact cutoff, and the difference when that date falls within the selected period. It also shows statement-line counts by state and unmatched unreversed ledger entries in the selected period. Each status list uses the selected period and paginates 100 rows at a time. All money values cross the service/UI boundary as decimal strings and are formatted with `BigInt`.

`finance.view` can see decrypted memos. Imports and mutations require `finance.manage`. Every supplied account, import, line, entry, and category id is scoped to the resolved firm and checked one at a time before remaining fields are validated; foreign ids return 404. Activity-log metadata records only ids, kinds, and counts, never amounts, memo text, or bank transaction ids. Reconciliation pages encrypt Inertia history and send `Cache-Control: private, no-store`.

### Interface

The pt-BR page is available at `/erp/financeiro/conciliacao` from Financeiro. It supports account selection, OFX/CSV upload, duplicate counts, suggestions, matching, entry creation, ignore/unignore, unmatch, and the period summary. Tables retain semantic headers and scroll inside named, keyboard-focusable containers on narrow screens.

## Consequences

- Re-importing a statement cannot create duplicate statement lines for the same account transaction.
- The original upload is not retained; imported line metadata and encrypted memos remain available for audit and reconciliation.
- Unmatching preserves the prior match as history and permits a later match.
- Statement-based entries remain subject to the same authorization, tenant scope, audit, personal-expense, and append-only rules as manually created entries.
- The account balance and statement closing balance can differ; the interface reports the exact difference rather than adjusting ledger records.
