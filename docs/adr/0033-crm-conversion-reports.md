# ADR 0033: CRM conversion reports

- **Status:** Accepted
- **Issue:** #38
- **Legal basis:** [CRM legal rules](../domain/crm-legal-rules.md), rule 15 (LGPD arts. 6º, 7º IX, 12 and 16 IV; CED arts. 39 and 42 IV). Rule 4 and [ADR 0030](0030-crm-retention-and-erasure.md) set the retention that keeps the historical rows.

## Context

Rule 15 allows conversion reports by lawyer, limited to administrators and never public. Once a lead is erased, [ADR 0030](0030-crm-retention-and-erasure.md) keeps only aggregate counts in `crm_funnel_aggregates`. Reports must add those counts to the live opportunities for the same dimensions.

## Decision

**Page.** `GET /erp/crm/relatorios` renders `Erp/Crm/Reports` and is listed in the CRM sidebar for administrators. The handler checks `FirmUserPolicy::view_crm_reports` (Administrator profile only) before it reads the query string, so every other profile gets `403` whatever the URL holds. Everything is scoped to the resolved firm.

**Data sources.** `crm_reports::summary(firm_id, filters)` runs one SQL statement over two sources and folds the rows in Rust:

- live `opportunities`, joined to `contacts` for the channel (`contacts.source`), grouped by the opportunity's status, practice area, loss reason and responsible membership;
- `crm_funnel_aggregates` rows for the same firm.

Retention writes the aggregate rows in the same transaction that deletes the opportunities they count, so a row is never counted twice.

**Cohort rule.** Every count is bucketed by the opportunity's creation month, `date_trunc('month', created_at AT TIME ZONE 'America/Sao_Paulo')`. This is the same expression retention uses when it writes the aggregates. A January opportunity won in March counts in January. Months are judged in America/Sao_Paulo, so an opportunity created at 02:30 UTC on the 1st belongs to the previous month.

**Dimensions.** The response contains:

- `totals`: created, won, lost, open (live only, since aggregates never hold open rows) and the conversion rate;
- `by_month`: created, won and lost for every month in the range, zero-filled;
- `by_area`: the same counts per practice area, for areas with at least one opportunity;
- `by_loss_reason`: the count per objective loss reason;
- `by_lawyer`: won, lost and conversion per responsible membership. Each row has a `kind`: `member` (with the name from the firm's memberships), `unassigned` ("Sem responsável") or `removed` ("Membro removido", for a membership that no longer belongs to the firm). Aggregate rows have no foreign key on the assignee, so a removed member keeps its counts. All removed memberships are merged into one row, so no other firm's membership id or name is shown;
- `by_channel`: the same counts per `contacts.source`, which is the source channel.

**Conversion.** `conversion_bp = won / (won + lost)` in basis points, using half-up integer arithmetic: `(2·won·10000 + d) / (2·d)` with `d = won + lost`. The result is `null` when `d = 0`. The UI formats it as a percentage with one decimal in pt-BR, from the integer value only (for example "33,3%").

**Filters.** Query parameters `de` and `ate` are months (`YYYY-MM`, inclusive). They default to the last 12 months ending with the current month in America/Sao_Paulo. Optional `area` takes a practice area and `canal` takes a `contacts.source` value. Validation failures use `InvalidInput`, which gives JSON clients `422` with pt-BR messages keyed by field (`de`, `ate`, `area`, `canal`). Browser requests are redirected back to the form with the same errors, the standard Laravel behavior for web requests. A range longer than 36 months, or `ate` before `de`, is invalid.

**Privacy (no PII).** The props carry counts, enum keys and, for administrators only, member names from the firm's own memberships. They carry no contact names, emails, phones, descriptions, titles, contact ids or membership ids. Nothing is logged. The PII test in `tests/crm_reports.rs` renders the page with distinctive contact data and checks that none of it reaches the response.

**Scope.** No chart library, no CSV export and no drill-down to individual opportunities. Tables scroll inside their own container at 390px. The page follows the existing ERP shell, and its tables have `<caption>` and `<th scope>`.

## Consequences

- The `TODO(#38)` in `crm_retention.rs` now points to this ADR.
- The conversion rate for a lawyer, a practice area or a channel is computed from the same counts as the totals, so the sums always agree.
- Filters and month spans are checked on the server before any SQL runs.
- Accessibility was checked by code review only. The axe check (WCAG 2.1 AA) on the rendered page is pending, because no browser tool was available for this change.
