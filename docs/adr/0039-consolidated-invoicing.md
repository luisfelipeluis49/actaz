# ADR 0039: Consolidated invoicing

- **Status:** Accepted
- **Issue:** #45
- **Depends on:** [Finance core (ADR 0035)](0035-finance-core.md), [timesheets (ADR 0036)](0036-timesheets-with-rate-masking.md), [payables and receivables (ADR 0037)](0037-finance-payables-receivables.md)
- **Legal rules:** 11, 17, 18, 19 and 22 in [finance legal rules](../domain/finance-legal-rules.md)

## Context

Approved time entries need a controlled route into a client invoice and the existing receivable-title subledger. A draft must reserve its entries across concurrent requests, an issued invoice must be immutable, and cancellation must restore the approved time entries without erasing the number or accounting trail.

M1 legal cases link to their client directly through `legal_cases.contact_id`. The existing `contacts.contact_type` only distinguishes `lead` from `client`; it does not distinguish PF from PJ. The invoicing schema therefore adds `contacts.is_company` (false by default) and an administrator classifies corporate clients before applying company withholding rules.

## Decisions

- `invoices` and `invoice_items` are firm-scoped. Entries can be reserved once by a partial unique index over active time-item reservations. Drafts created from the queue default to every selected client's eligible entry; staff may add or remove time items, administrators may add manual items, and draft deletion clears entry links and deletes the draft. An issued invoice is retained.
- Emission takes the established finance lock order: firm fiscal settings, revenue category, then reserved time-entry rows. It snapshots the case billing mode and `mask_rates` value on each time item. The firm row serializes invoice numbers by year; cancelled numbers remain counted and are never reused.
- Invoice amounts and tax calculations use integer cents and half-up rounding. IRRF is calculated at 1.5% and waived at or below R$ 10,00 per invoice. CSRF is calculated at 4.65% over the current invoice plus earlier emitted, non-cancelled invoices for the same payer and issue month; withholding is the positive difference between cumulative tax and amounts already withheld when cumulative tax exceeds R$ 10,00. Managers configure the ISS retention percentage in basis points; it is suppressed for ISS fixo.
- PF clients and Simples Nacional firms have no withholding. Simples has a notice to attach its declaration. Autonomous lawyers receive the RPA warning and no IRPF/INSS calculation. The invoice draft can flag a public-body payer for an IN RFB 1.234/2012 notice.
- The generic service text is generated at emission from the invoice number and competence month. Time item descriptions are generic; manual descriptions and any internal free text are encrypted and included in key rotation. The invoice number, dates, tax amounts, generated description, item amounts and masking snapshots cannot change after emission; only NFS-e fields or a narrowly checked cancellation may change.
- Cancellation is allowed only without active settlements. It cancels the linked receivable title and logs the invoice id and kind in the same transaction. A transaction-local database exception permits only `status` and `invoice_id` to change on the linked billed entries when that invoice and its title are both cancelled in that transaction. It cannot change time, rate snapshots or descriptions.
- Staff see case data only after the existing case visibility check. Inaccessible queue entries are aggregated as “Processo restrito”, with a count and amount but no case id. The client-facing print view uses the generic service description, snapshots the four time-item masking cases from ADR 0036 (including band subtotals for masked hourly cases with multiple rates), and never prints member names or internal work notes. Invoice pages and the print view use encrypted Inertia history and `private, no-store`.

## Consequences

- Expenses and case-fee milestones are intentionally not in the queue yet; they remain in #44 and #42. The #43 migration's old TODO comment remains historical because migrations are forward-only; this issue replaces the transition trigger in its own migration.
- NFS-e is recorded after emission and missing data warns without blocking. Autonomous lawyers see the receipt/RPA label and no automatic IRPF/INSS calculation.
- The finance receivable is the invoice's net amount and links to the client contact. The existing title service remains the source of truth for settlement and cancellation status.
- Full invoice editing, external tax authority integration and automatic RPA tax calculations remain out of scope.
