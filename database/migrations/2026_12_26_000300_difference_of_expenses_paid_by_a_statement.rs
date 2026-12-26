use laravel::db::Transaction;

/// An expense that a statement paid from the client's money has the same difference as one on an invoice, when a refund
/// of the other party is undone later (#519, ADR 0099).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [CHARGED, DIFFERENCE] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

// What the client was charged for an expense, and who that client is. A statement counts until it is reversed. One that
// paid a receivable is that receivable's payment, so the receivable goes first. No row: nobody was charged yet.
const CHARGED: &str = "CREATE FUNCTION case_expense_charged(p_firm_id BIGINT, p_expense_id BIGINT)
        RETURNS TABLE (cents BIGINT, contact_id BIGINT) LANGUAGE sql STABLE AS $$
        SELECT charged.cents, charged.contact_id FROM (
            SELECT 1 AS place, l.allocation_cents::bigint AS cents, tl.contact_id
            FROM case_expense_title_links l
            LEFT JOIN finance_title_links tl ON tl.firm_id=l.firm_id AND tl.title_id=l.title_id
            WHERE l.firm_id=p_firm_id AND l.expense_id=p_expense_id AND l.active
            UNION ALL
            SELECT 2, se.amount_cents::bigint, s.contact_id
            FROM client_fund_statement_expenses se
            JOIN client_fund_statements s ON s.firm_id=se.firm_id AND s.id=se.statement_id
            WHERE se.firm_id=p_firm_id AND se.expense_id=p_expense_id
              AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=s.firm_id AND r.statement_id=s.id)
        ) charged ORDER BY charged.place LIMIT 1
        $$";

// The function of 2026_12_26_000201, with both ways to charge the client.
const DIFFERENCE: &str = "CREATE OR REPLACE FUNCTION case_expense_difference_cents(p_firm_id BIGINT, p_expense_id BIGINT, p_given_up BOOLEAN)
        RETURNS BIGINT LANGUAGE sql STABLE AS $$
        SELECT COALESCE((
            SELECT GREATEST(e.amount_cents-charged.cents-COALESCE((
                SELECT sum(op.firm_cents) FROM case_expense_opponent_reimbursements op
                WHERE op.firm_id=e.firm_id AND op.expense_id=e.id AND op.firm_entry_id IS NOT NULL
                  AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)
                  AND NOT EXISTS(SELECT 1 FROM finance_title_settlements s WHERE s.firm_id=op.firm_id AND s.entry_id=op.firm_entry_id)
            ),0)-case_expense_settled_differences_cents(e.firm_id,e.id,p_given_up),0)
            FROM case_expenses e, case_expense_charged(e.firm_id,e.id) charged
            WHERE e.firm_id=p_firm_id AND e.id=p_expense_id AND e.reimbursable AND e.status<>'cancelada'
        ),0)::bigint
        $$";
