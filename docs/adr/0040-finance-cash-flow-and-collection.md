# ADR 0040: Cash flow and receivable collection

- **Status:** Accepted
- **Issue:** #48
- **Related decisions:** [Finance core](0035-finance-core.md), [Payables and receivables](0037-finance-payables-receivables.md), [Bank reconciliation](0038-bank-reconciliation.md), [Finance legal rules](../domain/finance-legal-rules.md), rules 13–17.

## Context

Firms need a forecast that distinguishes bank movements already recorded from principal still due, a view of overdue receivables, and repeatable calculations for contractual and statutory late charges. Collection reminders must preserve the client relationship and professional secrecy. The work extends the append-only finance ledger and title/settlement model from ADRs 0035 and 0037; it does not add payment rails or contact delivery infrastructure.

## Decisions

### Cash flow and aging

`finance.view` can open the cash-flow, delinquency, and economic-index pages. Cash flow reports ledger entries by movement date and open or partial titles by due date, using only the remaining principal. Overdue titles are grouped into a separate `Vencidos` bucket. The initial balance is the current ledger balance for the selected account or all accounts; projected net amounts update the running balance. Users can group by day, week, or month and select a date range no wider than twelve months before and after the current date. Transfers and `passivo_terceiros` categories are excluded. For `autonomo_pf`, personal expenses appear in a separate column.

Delinquency lists only open and partial receivables. It computes overdue days from `America/Sao_Paulo` and groups balances into 1–30, 31–60, 61–90, and over 90 days. Pages that include financial or case-linked data encrypt Inertia history and send `Cache-Control: private, no-store`. Sealed or otherwise inaccessible cases are labeled `Processo restrito`.

All amounts cross the service and UI boundary as integer-cent strings; the UI formats them with `BigInt`. CSV text cells are quoted and formula-prefixed with an apostrophe.

### Contract charges and economic indices

`finance_title_charges` stores the charge configuration separately from the receivable title. This keeps title and settlement accounting unchanged when terms are edited. The title configuration stores a multa rate in basis points, a charge mode (`legal`, `contratual`, or `nenhum`), and the optional fixed monthly contractual rate. The multa defaults to 0%; up to 10% is accepted without confirmation, 10.01% through 100% requires explicit confirmation, and values above 100% are rejected. The same warning applies above 20% because of the reduction risk in Civil Code art. 413. If applied, multa is calculated on the original principal.

The firm-scoped `economic_indices` table stores monthly `ipca` and `taxa_legal` rates as signed parts per million. In legal mode, IPCA is compounded from the due date through the selected payment date, then simple legal interest is applied to the corrected principal; negative legal rates count as zero. Partial months prorate each monthly rate by elapsed days over days in that month. Exact integer fractions backed by arbitrary-precision integers carry the rate and proration values without intermediate rounding; correction, interest, and multa each round half-up to cents once at the end of that component. A missing required month returns an error naming the month; the UI leaves the extra amount blank instead of estimating it. Contractual mode uses simple monthly interest in basis points without an index. The settle form suggests the calculated extra amount, which a user may edit or set to zero; charges are never added automatically.

Index values are maintained by finance administrators. Importing official Bacen SGS series is deferred to M7 (`TODO(M7)`).

### Reminders and outbox

Receivables with a client contact channel start with the default schedule D-2, D+3, D+7, D+15, and D+30 and a default legal charge configuration (0% multa). This also applies to receivables created when a consolidated invoice is issued (#45). `finance.manage` can replace the reminder schedule with up to five unique offsets from -30 through +30. A reminder is scheduled for 09:00 in the contact's time zone. Weekends, national holidays, and times outside 08:00–18:00 shift to the next weekday slot that is not a national holiday. The selected IANA time zone is validated and saved on the contact; the default is `America/Sao_Paulo`.

The hourly sweep writes due email and WhatsApp reminders only for client contacts with the requested channel to `collection_outbox`, storing the channel and contact ID as the recipient reference rather than copying an address. The fixed pt-BR message always identifies the receivable by its internal title ID, including titles generated from invoices; it never includes the invoice/document number, free text, case facts, opposing parties, or case numbers. It includes the remaining principal, due date, and firm contact. Delivery is deferred to the M7 notifications work (`TODO(M7)`); this feature makes no external API calls. Replacing a schedule deactivates its old reminder rows and creates new reminder IDs, preserving outbox history while allowing future sends. A paid or cancelled title deactivates future reminders and cancels pending outbox rows in the settlement or cancellation transaction. Contact erasure cancels pending outbox rows and deactivates linked reminder schedules before finance links are removed; deleting a lead also deletes its outbox rows through the contact foreign key. Client anonymization keeps historical outbox rows linked to the anonymized contact but prevents future delivery.

Once a receivable is at least 30 days overdue, the sweep creates one internal task, assigned to the case's responsible lawyer or, when there is no case, a firm administrator. A partial unique index on `(firm_id, collection_title_id)` makes task creation idempotent. Outbox rows are unique by reminder, so repeated sweeps cannot duplicate them.

### Collection limits and audit

The title interface shows the fixed rule-15 notice: “Protesto de faturas, duplicatas e inscrição em cadastros de inadimplentes são vedados (CED arts. 52–54). Antes de cobrança judicial, é necessário renunciar ao mandato.” No protest, credit-bureau, or duplicata workflow is provided.

All routes resolve the user's firm and authorize before resolving supplied IDs one at a time. Foreign-firm titles, indices, and reminders return 404; finance mutations require `finance.manage`, while views require `finance.view`. Audit entries record only the resource kind or ID, never amounts, index values, contact details, or case text.

## Consequences

- Forecasting and aging use the same finance title and settlement ledger as the rest of the finance module.
- Late-charge calculations remain deterministic and reproducible from stored monthly index rows.
- Reminder generation is auditable and safe to retry, while message delivery remains an explicit later integration.
- Missing index data is visible and blocks a computed suggestion until an administrator records the required month.
- Professional collection restrictions are represented as a fixed notice and generic reminder template; the module does not create prohibited collection instruments.
