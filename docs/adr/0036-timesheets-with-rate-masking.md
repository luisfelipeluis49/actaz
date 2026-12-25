# ADR 0036: Timesheets with optional rate masking

- **Status:** Accepted
- **Issue:** #43
- **Legal decisions:** Rule 11 and Rule 17 from the Gemini-reviewed finance rules; CED art. 48 §1º and CC art. 422.

## Context

The firm needs a standalone time entry and approval workflow before invoice billing (#45). Client reports must describe work and its total hours and amount while protecting internal pay and respecting sealed-case access.

## Decision

`time_entries`, `rate_bands`, `case_billing_configs`, and `case_rate_overrides` are firm-scoped and independent from the finance ledger. A membership has one firm-local seniority band and may have a default hourly rate; a case can override rates by band or set a blended rate. All money is integer cents; people type and read rates in reais (`1.500,00`), which the server parses strictly, so `500.00` is refused (#485). A request with the old field names in cents is refused and changes nothing. The report CSV shows reais as well. The page calls the blended rate "Tarifa única". Entry amounts round half up per entry using `(rate_cents × minutes + 30) / 60`, with checked `i128` intermediate arithmetic; they are never accumulated in floating point.

Entry descriptions are encrypted at rest for every case and are re-encrypted by `sealed:rotate-keys`. Rotation can change only the encrypted description value; every other column remains immutable, including on `faturado` entries. A database trigger and a transaction-scoped advisory lock enforce at most 1,440 minutes per member and day, including concurrent writes. Approval locks the entry, authorizes the locked row's current case, and snapshots the effective contracted rate (blended rate, then case band override, then member rate) and band code. Later rate or billing configuration changes cannot rewrite historical time. The database blocks invalid status changes and any update or deletion after `faturado`. Invoice billing alone may set that status; #45 now implements the transition.

Time logging requires `timesheet.log`, the case view permission, and visibility through `LegalCase::find_visible`. A sealed case outside the existing case-member, all-cases, or sealed-case-manager visibility policy is indistinguishable from a missing or cross-firm case (404). Authorized views record the established sealed-case view log. Supervised members use that same case visibility rule; the opportunity assistant restrictions from #124 are not extended to time entries.

Rate bands, member rates, per-case billing configuration, approval authority, and client reports are administrator controlled. A case's responsible lawyer may approve its entries as a record-level exception to the administrator-only `timesheet.approve` permission. Non-administrative page props omit rate and amount fields entirely.

The report always contains activity date, a generic third-party-safe activity description, hours, total hours split into billable and non-billable, and total amount. Internal work notes are never shown to a client (Rule 17). Only approved and billed entries appear; draft and submitted entries are excluded because their rates are not yet approved. Approved and billed lines use only their snapshots. Non-billable lines remain listed with zero amount and are excluded from per-entry totals and band subtotals. Fixed and monthly modes retain the contracted case amount. When unmasked, the report displays the member's band and contracted hourly rate on each line. When masked under a fixed, monthly, or blended contract, it omits per-entry rates and amounts and retains only the totals. Under a masked hourly contract with multiple distinct rates, it omits member names and shows band subtotals (band, billable hours, contracted rate and subtotal) with an administrator-only warning on the on-screen configuration and report pages; the warning and member identities are omitted from print output and CSV. CSV cells prefix formula-leading `=`, `+`, `-`, `@`, tab, and carriage-return characters with an apostrophe.

All time-entry writes add an activity row in the same transaction. Metadata contains only the entry id and status; it excludes description, duration and money. Sensitive Inertia pages encrypt browser history and send `Cache-Control: private, no-store`.

"Minhas horas" shows one week, `?semana=<any day of it>`, and starts with the current one (#519). Drafts of earlier weeks are announced on every week after them, with their number, their duration and a link to the latest one, because a draft that nobody sends is never billed.

## Consequences

- Timekeeping is usable without the unmerged finance-core PR #137 or its tables.
- Billing an approved entry into an invoice, and the `faturado` transition, are implemented in #45.
- Client reports use the case's existing `contracted_fee_cents` as the total for fixed/monthly billing modes; hourly and blended totals are calculated from approved entry snapshots.
- Case visibility is the enforcement boundary for supervised members; no opportunity-level assistant rule is duplicated here.
