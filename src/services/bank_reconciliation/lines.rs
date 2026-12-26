use laravel::db;

use super::{
    ENTRIES, ReconciliationEntry, STATEMENT_LINES, StatementLinePage, StatementLineView, StoredReconciliationEntry,
    StoredStatementLine, StoredSuggestion, Suggestion,
};
use crate::services::finance;
use crate::support::lenient_encrypted::shown;

const PAGE_SIZE: i64 = 100;

pub async fn statement_lines(firm_id: i64, account_id: i64, status: &str) -> laravel::Result<Vec<StatementLineView>> {
    Ok(
        statement_lines_page(firm_id, account_id, status, "0001-01", "9999-12", 1)
            .await?
            .lines,
    )
}

pub async fn statement_lines_page(
    firm_id: i64,
    account_id: i64,
    status: &str,
    from: &str,
    until: &str,
    page: i64,
) -> laravel::Result<StatementLinePage> {
    let requested_page = page.max(1);
    let count = count_statement_lines(firm_id, account_id, status, from, until).await?;
    let last_page = (count + PAGE_SIZE - 1) / PAGE_SIZE;
    let page = requested_page.min(last_page.max(1));
    let offset = (page - 1) * PAGE_SIZE;
    let rows = statement_line_rows(firm_id, account_id, status, from, until, offset).await?;
    Ok(StatementLinePage {
        lines: statement_line_views(firm_id, rows).await?,
        page,
        last_page: last_page.max(1),
    })
}

async fn count_statement_lines(
    firm_id: i64,
    account_id: i64,
    status: &str,
    from: &str,
    until: &str,
) -> laravel::Result<i64> {
    let count = db::query!(
        "SELECT count(*) FROM bank_statement_lines WHERE firm_id = {firm_id} AND account_id = {account_id}
        AND status = {status} AND posted_on >= (({from} || '-01')::date)
        AND posted_on < (({until} || '-01')::date + INTERVAL '1 month')"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    Ok(count)
}

async fn statement_line_rows(
    firm_id: i64,
    account_id: i64,
    status: &str,
    from: &str,
    until: &str,
    offset: i64,
) -> laravel::Result<Vec<StoredStatementLine>> {
    db::query!(
        "SELECT l.id, l.posted_on::text AS posted_on, l.amount_cents, l.memo_encrypted,
        l.status, l.ignored_reason, m.entry_id AS matched_entry_id, e.description AS matched_description,
        efl.legal_case_id AS matched_legal_case_id
        FROM bank_statement_lines l
        LEFT JOIN bank_reconciliation_matches m ON m.firm_id = l.firm_id AND m.line_id = l.id AND m.unmatched_at IS NULL
        LEFT JOIN finance_entries e ON e.firm_id = m.firm_id AND e.id = m.entry_id
        LEFT JOIN finance_entry_links efl ON efl.firm_id = e.firm_id AND efl.entry_id = e.id
        WHERE l.firm_id = {firm_id} AND l.account_id = {account_id} AND l.status = {status}
        AND l.posted_on >= (({from} || '-01')::date)
        AND l.posted_on < (({until} || '-01')::date + INTERVAL '1 month')
        ORDER BY l.posted_on DESC, l.id DESC LIMIT {PAGE_SIZE} OFFSET {offset}"
    )
    .select_as::<StoredStatementLine>()
    .await
}

/// Builds the page view; suggestions are only looked up for lines still pending.
async fn statement_line_views(firm_id: i64, rows: Vec<StoredStatementLine>) -> laravel::Result<Vec<StatementLineView>> {
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let suggestions = if row.status == "pendente" {
            suggestions(firm_id, row.id).await?
        } else {
            Vec::new()
        };
        result.push(StatementLineView {
            id: row.id,
            posted_on: row.posted_on,
            amount_cents: row.amount_cents.to_string(),
            memo: shown(&row.memo_encrypted, STATEMENT_LINES, row.id),
            status: row.status,
            ignored_reason: row.ignored_reason,
            suggestions,
            matched_entry_id: row.matched_entry_id,
            matched_entry_description: row
                .matched_description
                .shown(ENTRIES, row.matched_entry_id.unwrap_or_default()),
            matched_entry_case_reference: None,
            matched_entry_legal_case_id: row.matched_legal_case_id,
        });
    }
    Ok(result)
}

/// Unmatched entries with the amount and direction of the line, up to three days away. What belongs to a closed month is
/// booked later, so a line of one also gets the later entries, those that correct its month first (ADR 0100).
pub(super) async fn suggestions(firm_id: i64, line_id: i64) -> laravel::Result<Vec<Suggestion>> {
    let today = finance::today()?;
    let rows = db::query!(
        "SELECT e.id AS entry_id, e.occurred_on::text AS occurred_on, paid.day::text AS paid_on,
        e.amount_cents::text AS amount_cents, e.direction, e.description,
        abs(COALESCE(paid.day, e.occurred_on) - l.posted_on)::integer AS date_distance, efl.legal_case_id
        FROM bank_statement_lines l JOIN finance_entries e ON e.firm_id = l.firm_id
        AND e.account_id = l.account_id AND e.amount_cents = abs(l.amount_cents)
        AND ((l.amount_cents > 0 AND e.direction = 'entrada') OR (l.amount_cents < 0 AND e.direction = 'saida'))
        LEFT JOIN LATERAL (SELECT min(cs.provider_paid_on) AS day FROM finance_charge_settlements cs
            WHERE cs.firm_id = e.firm_id AND cs.entry_id = e.id) paid ON true
        LEFT JOIN finance_entry_links efl ON efl.firm_id = e.firm_id AND efl.entry_id = e.id
        WHERE l.firm_id = {firm_id} AND l.id = {line_id} AND l.status = 'pendente'
        AND (COALESCE(paid.day, e.occurred_on) BETWEEN l.posted_on - 3 AND l.posted_on + 3
            OR (paid.day IS NULL AND e.occurred_on > l.posted_on AND e.occurred_on <= {today}::date
                AND EXISTS (SELECT 1 FROM finance_month_closures mc WHERE mc.firm_id = l.firm_id
                    AND mc.month = date_trunc('month', l.posted_on)::date AND mc.reopened_at IS NULL)))
        AND e.reverses_entry_id IS NULL
        AND NOT EXISTS (SELECT 1 FROM finance_entries r WHERE r.firm_id = e.firm_id AND r.reverses_entry_id = e.id)
        AND NOT EXISTS (SELECT 1 FROM bank_reconciliation_matches m WHERE m.firm_id = e.firm_id
            AND m.entry_id = e.id AND m.unmatched_at IS NULL)
        ORDER BY abs(COALESCE(paid.day, e.occurred_on) - l.posted_on) > 3,
            e.corrects_month IS NOT DISTINCT FROM date_trunc('month', l.posted_on)::date DESC,
            abs(COALESCE(paid.day, e.occurred_on) - l.posted_on), e.id LIMIT 5"
    )
    .select_as::<StoredSuggestion>()
    .await?;
    Ok(rows.into_iter().map(Suggestion::from).collect())
}

impl From<StoredSuggestion> for Suggestion {
    fn from(row: StoredSuggestion) -> Self {
        Self {
            description: shown(&row.description, ENTRIES, row.entry_id),
            entry_id: row.entry_id,
            occurred_on: row.occurred_on,
            paid_on: row.paid_on,
            amount_cents: row.amount_cents,
            direction: row.direction,
            date_distance: row.date_distance,
            legal_case_id: row.legal_case_id,
            case_reference: None,
        }
    }
}

pub async fn reconciliation_entry(firm_id: i64, entry_id: i64) -> laravel::Result<Option<ReconciliationEntry>> {
    let row = db::query!(
        "SELECT e.id, e.account_id, e.category_id, e.amount_cents::text AS amount_cents, e.direction,
        e.occurred_on::text AS occurred_on, e.description, e.reverses_entry_id, efl.legal_case_id
        FROM finance_entries e LEFT JOIN finance_entry_links efl ON efl.firm_id = e.firm_id AND efl.entry_id = e.id
        WHERE e.firm_id = {firm_id} AND e.id = {entry_id}"
    )
    .select_as::<StoredReconciliationEntry>()
    .await?
    .into_iter()
    .next();
    Ok(row.map(|row| ReconciliationEntry {
        id: row.id,
        account_id: row.account_id,
        category_id: row.category_id,
        amount_cents: row.amount_cents,
        direction: row.direction,
        occurred_on: row.occurred_on,
        description: shown(&row.description, ENTRIES, row.id),
        reverses_entry_id: row.reverses_entry_id,
        legal_case_id: row.legal_case_id,
        case_reference: None,
    }))
}
