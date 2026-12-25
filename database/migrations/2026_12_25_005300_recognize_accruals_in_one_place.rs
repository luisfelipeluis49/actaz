use laravel::db::Transaction;

/// What the accrual basis recognizes, in one place for the books, the budget and the tax estimate (#519, ADR 0044):
/// issued invoices at their gross fee and the other titles by competence month, paid or not, and the entries that are
/// not the payment of a title. An invoice has the category of its fee title.
///
/// A title counts at the price agreed, so what a payment adds (late fee) or takes off (discount) is a movement of its
/// own, a `price_adjustment` in the month of the payment, below zero for a discount. When the payment is reversed the
/// same amount is taken back in the month of the reversal, so an earlier month never changes.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE VIEW finance_accrual_movements AS
            SELECT r.firm_id, r.month, r.category_id, c.nature, c.code AS category_code, r.direction, r.amount_cents,
                r.price_adjustment
            FROM (
                SELECT e.firm_id, e.competence_month AS month, e.category_id, e.direction::text AS direction, e.amount_cents,
                    false AS price_adjustment
                FROM finance_entries e
                WHERE NOT EXISTS (SELECT 1 FROM finance_title_settlements s
                                   WHERE s.firm_id = e.firm_id AND (s.entry_id = e.id OR s.reversed_by_entry_id = e.id))
                UNION ALL
                SELECT i.firm_id, i.competence_month,
                    COALESCE(ft.category_id, (SELECT f.id FROM finance_categories f
                                               WHERE f.firm_id = i.firm_id AND f.code = 'honorarios_contratuais')),
                    'entrada', i.gross_cents, false
                FROM invoices i
                LEFT JOIN finance_titles ft ON ft.firm_id = i.firm_id AND ft.id = i.receivable_title_id
                WHERE i.status = 'emitida' AND i.gross_cents > 0
                UNION ALL
                SELECT t.firm_id, t.competence_month, t.category_id,
                    CASE t.kind WHEN 'receber' THEN 'entrada' ELSE 'saida' END, t.amount_cents, false
                FROM finance_titles t
                WHERE t.status <> 'cancelado'
                  AND NOT EXISTS (SELECT 1 FROM invoices i
                                   WHERE i.firm_id = t.firm_id AND i.receivable_title_id = t.id AND i.status = 'emitida')
                UNION ALL
                SELECT s.firm_id, date_trunc('month', e.occurred_on)::date, t.category_id,
                    CASE t.kind WHEN 'receber' THEN 'entrada' ELSE 'saida' END,
                    CASE WHEN e.id = s.entry_id THEN s.acrescimo_cents - s.desconto_cents
                         ELSE s.desconto_cents - s.acrescimo_cents END, true
                FROM finance_title_settlements s
                JOIN finance_titles t ON t.firm_id = s.firm_id AND t.id = s.title_id
                JOIN finance_entries e ON e.firm_id = s.firm_id AND e.id IN (s.entry_id, s.reversed_by_entry_id)
                WHERE s.acrescimo_cents <> s.desconto_cents
            ) r
            JOIN finance_categories c ON c.firm_id = r.firm_id AND c.id = r.category_id",
    )
    .statement()
    .await?;
    Ok(())
}
