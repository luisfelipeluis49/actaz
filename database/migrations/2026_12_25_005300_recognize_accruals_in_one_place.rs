use laravel::db::Transaction;

/// What the accrual basis recognizes, in one place for the books, the budget and the tax estimate (#519, ADR 0044):
/// issued invoices at their gross fee and the other titles by competence month, paid or not, and the entries that are
/// not the payment of a title. An invoice has the category of its fee title.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE VIEW finance_accrual_movements AS
            SELECT r.firm_id, r.month, r.category_id, c.nature, c.code AS category_code, r.direction, r.amount_cents
            FROM (
                SELECT e.firm_id, e.competence_month AS month, e.category_id, e.direction::text AS direction, e.amount_cents
                FROM finance_entries e
                WHERE NOT EXISTS (SELECT 1 FROM finance_title_settlements s
                                   WHERE s.firm_id = e.firm_id AND (s.entry_id = e.id OR s.reversed_by_entry_id = e.id))
                UNION ALL
                SELECT i.firm_id, i.competence_month,
                    COALESCE(ft.category_id, (SELECT f.id FROM finance_categories f
                                               WHERE f.firm_id = i.firm_id AND f.code = 'honorarios_contratuais')),
                    'entrada', i.gross_cents
                FROM invoices i
                LEFT JOIN finance_titles ft ON ft.firm_id = i.firm_id AND ft.id = i.receivable_title_id
                WHERE i.status = 'emitida' AND i.gross_cents > 0
                UNION ALL
                SELECT t.firm_id, t.competence_month, t.category_id,
                    CASE t.kind WHEN 'receber' THEN 'entrada' ELSE 'saida' END, t.amount_cents
                FROM finance_titles t
                WHERE t.status <> 'cancelado'
                  AND NOT EXISTS (SELECT 1 FROM invoices i
                                   WHERE i.firm_id = t.firm_id AND i.receivable_title_id = t.id AND i.status = 'emitida')
            ) r
            JOIN finance_categories c ON c.firm_id = r.firm_id AND c.id = r.category_id",
    )
    .statement()
    .await?;
    Ok(())
}
