use laravel::db::Transaction;

/// What is still owed for an expense when a refund of the other party is undone after the client was charged (#519,
/// ADR 0099).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in DIFFERENCES.iter().chain(AMOUNTS).copied() {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

const DIFFERENCES: &[&str] = &[
    // One row for each difference that a person charged or gave up. An expense can have several, because refunds can be
    // undone one after the other. Its lines on invoices stay as they are: a line and a link hold one expense only once.
    "CREATE TABLE case_expense_differences (
        id BIGSERIAL PRIMARY KEY,
        firm_id BIGINT NOT NULL,
        expense_id BIGINT NOT NULL,
        amount_cents BIGINT NOT NULL CHECK (amount_cents > 0),
        title_id BIGINT,
        created_by BIGINT NOT NULL,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        UNIQUE (firm_id, title_id),
        FOREIGN KEY (firm_id, expense_id) REFERENCES case_expenses(firm_id, id) ON DELETE RESTRICT,
        FOREIGN KEY (firm_id, title_id) REFERENCES finance_titles(firm_id, id) ON DELETE RESTRICT,
        FOREIGN KEY (firm_id, created_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT
    )",
    "COMMENT ON COLUMN case_expense_differences.title_id IS 'The receivable that charges it; NULL when it was given up'",
    "CREATE INDEX case_expense_differences_expense ON case_expense_differences (firm_id, expense_id)",
    "CREATE FUNCTION case_expense_differences_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN RAISE EXCEPTION 'expense differences are append only'; END; $$",
    "CREATE TRIGGER case_expense_differences_immutable BEFORE UPDATE OR DELETE ON case_expense_differences
        FOR EACH ROW EXECUTE FUNCTION case_expense_differences_immutable()",
    "CREATE TRIGGER case_expense_differences_no_truncate BEFORE TRUNCATE ON case_expense_differences
        FOR EACH STATEMENT EXECUTE FUNCTION case_expense_differences_immutable()",
];

const AMOUNTS: &[&str] = &[
    // A receivable counts until it is cancelled. What was given up stays given up.
    "CREATE FUNCTION case_expense_settled_differences_cents(p_firm_id BIGINT, p_expense_id BIGINT, p_given_up BOOLEAN)
        RETURNS BIGINT LANGUAGE sql STABLE AS $$
        SELECT COALESCE(sum(d.amount_cents),0)::bigint FROM case_expense_differences d
        LEFT JOIN finance_titles t ON t.firm_id=d.firm_id AND t.id=d.title_id
        WHERE d.firm_id=p_firm_id AND d.expense_id=p_expense_id
          AND CASE WHEN d.title_id IS NULL THEN p_given_up ELSE t.status<>'cancelado' END
        $$",
    // The function of 2026_12_05_000450, less the differences where no receivable holds the expense.
    "CREATE OR REPLACE FUNCTION case_expense_outstanding_cents(p_firm_id BIGINT,p_expense_id BIGINT) RETURNS BIGINT LANGUAGE sql STABLE AS $$
        SELECT COALESCE((
            SELECT CASE WHEN l.title_id IS NOT NULL THEN
                CASE WHEN t.status IN ('aberto','parcial') THEN GREATEST(l.allocation_cents-COALESCE((
                    SELECT sum(a.amount_cents) FROM case_expense_settlement_allocations a
                    JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id
                    WHERE a.firm_id=e.firm_id AND a.title_id=l.title_id AND a.expense_id=e.id AND s.reversed_by_entry_id IS NULL
                ),0),0) ELSE 0 END
            ELSE GREATEST(e.amount_cents-COALESCE((
                SELECT sum(op.firm_cents) FROM case_expense_opponent_reimbursements op
                WHERE op.firm_id=e.firm_id AND op.expense_id=e.id AND op.firm_entry_id IS NOT NULL
                  AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)
            ),0)-case_expense_settled_differences_cents(e.firm_id,e.id,TRUE),0) END
            FROM case_expenses e
            LEFT JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active
            LEFT JOIN finance_titles t ON t.firm_id=l.firm_id AND t.id=l.title_id
            WHERE e.firm_id=p_firm_id AND e.id=p_expense_id
        ),0)::bigint
        $$",
    // Of an expense that a receivable holds: its amount, less the refunds that stand, less what the receivable took and
    // less the differences. A refund that settled a receivable is a payment of what that receivable took. With
    // p_given_up it is what the client can be asked for; without it, what the firm did not get back from anybody.
    "CREATE FUNCTION case_expense_difference_cents(p_firm_id BIGINT, p_expense_id BIGINT, p_given_up BOOLEAN)
        RETURNS BIGINT LANGUAGE sql STABLE AS $$
        SELECT COALESCE((
            SELECT GREATEST(e.amount_cents-l.allocation_cents-COALESCE((
                SELECT sum(op.firm_cents) FROM case_expense_opponent_reimbursements op
                WHERE op.firm_id=e.firm_id AND op.expense_id=e.id AND op.firm_entry_id IS NOT NULL
                  AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)
                  AND NOT EXISTS(SELECT 1 FROM finance_title_settlements s WHERE s.firm_id=op.firm_id AND s.entry_id=op.firm_entry_id)
            ),0)-case_expense_settled_differences_cents(e.firm_id,e.id,p_given_up),0)
            FROM case_expenses e
            JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active
            WHERE e.firm_id=p_firm_id AND e.id=p_expense_id AND e.reimbursable AND e.status<>'cancelada'
        ),0)::bigint
        $$",
];
