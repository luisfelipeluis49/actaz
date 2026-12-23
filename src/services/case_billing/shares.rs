//! Which case each receivable title belongs to, to the cent.
//!
//! A title linked to a case is that case's, sucumbência included. A reimbursement title, an invoice's too
//! (emitting one links its expenses to it), is split by its expense shares and their settlement allocations
//! (ADR 0041). An invoice's fee title is split in proportion to its fee items (ADR 0039). Whatever is left,
//! such as a manual line, belongs to no case.

use laravel::db::{self, FromRow};

#[derive(Debug, FromRow)]
struct PartRow {
    title_id: i64,
    amount_cents: i64,
    paid_cents: i64,
    contact_id: Option<i64>,
    linked_case_id: Option<i64>,
    part_case_id: Option<i64>,
    paid_weight: Option<i64>,
    open_weight: Option<i64>,
}

/// One case's part of one receivable title.
#[derive(Debug, PartialEq, Eq)]
pub struct Share {
    pub title_id: i64,
    pub case_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub invoiced_cents: i64,
    pub received_cents: i64,
    pub open_cents: i64,
}

/// The firm's receivable titles that were not cancelled, split by case, in one query.
pub async fn receivable_shares(firm_id: i64) -> laravel::Result<Vec<Share>> {
    let rows = db::query!(
        "WITH receivables AS (
            SELECT t.id, t.amount_cents, l.contact_id, l.legal_case_id AS linked_case_id,
                COALESCE((SELECT sum(s.principal_cents) FROM finance_title_settlements s
                    WHERE s.firm_id=t.firm_id AND s.title_id=t.id AND s.reversed_by_entry_id IS NULL), 0)::bigint AS paid_cents
            FROM finance_titles t LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
            WHERE t.firm_id={firm_id} AND t.kind='receber' AND t.status<>'cancelado'
         ), parts AS (
            SELECT x.title_id, e.legal_case_id AS case_id, a.paid AS paid_weight,
                GREATEST(x.allocation_cents - a.paid, 0) AS open_weight
            FROM case_expense_title_links x
            JOIN case_expenses e ON e.firm_id=x.firm_id AND e.id=x.expense_id
            CROSS JOIN LATERAL (
                SELECT COALESCE(sum(a.amount_cents), 0)::bigint AS paid FROM case_expense_settlement_allocations a
                JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id
                WHERE a.firm_id=x.firm_id AND a.title_id=x.title_id AND a.expense_id=x.expense_id
                  AND s.reversed_by_entry_id IS NULL
            ) a
            WHERE x.firm_id={firm_id} AND x.active
            UNION ALL
            SELECT i.receivable_title_id, ii.legal_case_id_snapshot, 0::bigint, ii.amount_cents
            FROM invoices i JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
            WHERE i.firm_id={firm_id} AND i.status='emitida' AND i.receivable_title_id IS NOT NULL
              AND ii.kind IN ('tempo','manual')
         )
         SELECT r.id AS title_id, r.amount_cents, r.paid_cents, r.contact_id, r.linked_case_id,
            p.case_id AS part_case_id, p.paid_weight, p.open_weight
         FROM receivables r LEFT JOIN parts p ON p.title_id=r.id AND r.linked_case_id IS NULL
         ORDER BY r.id, p.case_id"
    )
    .select_as::<PartRow>()
    .await?;
    Ok(rows.chunk_by(|a, b| a.title_id == b.title_id).flat_map(split).collect())
}

/// Every (title, case) pair of the titles that are wholly or partly this case's, so a caller can tell which
/// other cases each of them touches. No settlement is read.
pub async fn titles_touching(firm_id: i64, case_id: i64) -> laravel::Result<Vec<(i64, i64)>> {
    db::query!(
        "WITH touches AS (
            SELECT title_id, legal_case_id AS case_id FROM finance_title_links
            WHERE firm_id={firm_id} AND legal_case_id IS NOT NULL
            UNION
            SELECT x.title_id, e.legal_case_id FROM case_expense_title_links x
            JOIN case_expenses e ON e.firm_id=x.firm_id AND e.id=x.expense_id
            WHERE x.firm_id={firm_id} AND x.active
            UNION
            SELECT i.receivable_title_id, ii.legal_case_id_snapshot FROM invoices i
            JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
            WHERE i.firm_id={firm_id} AND i.status='emitida' AND i.receivable_title_id IS NOT NULL
              AND ii.kind IN ('tempo','manual') AND ii.legal_case_id_snapshot IS NOT NULL
         )
         SELECT title_id, case_id FROM touches
         WHERE title_id IN (SELECT title_id FROM touches WHERE case_id={case_id})"
    )
    .select_as::<(i64, i64)>()
    .await
}

/// Splits one title over its parts; the shares add up to the title, received and open alike.
fn split(rows: &[PartRow]) -> Vec<Share> {
    let title = &rows[0];
    let weight = |row: &PartRow| row.paid_weight.unwrap_or(0) + row.open_weight.unwrap_or(0);
    let weights: Vec<i64> = rows.iter().map(weight).collect();
    if title.linked_case_id.is_some() || !any_weight(&weights) {
        return vec![share(title, title.linked_case_id, title.amount_cents, title.paid_cents)];
    }
    let paid_weights: Vec<i64> = rows.iter().map(|row| row.paid_weight.unwrap_or(0)).collect();
    let amounts = split_amounts(title.amount_cents, title.paid_cents, &weights, &paid_weights);
    rows.iter()
        .zip(amounts)
        .map(|(row, (invoiced, received))| share(title, row.part_case_id, invoiced, received))
        .collect()
}

/// Each part's invoiced and received cents. The amount is divided first; what was paid follows the parts'
/// own settlement allocations and, when there are none (an invoice), their share of the amount. That order
/// keeps a share that divides exactly exact, and no part receives more than it was invoiced.
fn split_amounts(amount: i64, paid: i64, weights: &[i64], paid_weights: &[i64]) -> Vec<(i64, i64)> {
    let invoiced = apportion(amount, weights);
    let received = apportion(paid, preferred(paid_weights, &invoiced));
    invoiced.into_iter().zip(received).collect()
}

fn share(title: &PartRow, case_id: Option<i64>, invoiced_cents: i64, received_cents: i64) -> Share {
    Share {
        title_id: title.title_id,
        case_id,
        contact_id: title.contact_id,
        invoiced_cents,
        received_cents,
        open_cents: invoiced_cents - received_cents,
    }
}

fn any_weight(weights: &[i64]) -> bool {
    weights.iter().any(|weight| *weight > 0)
}

fn preferred<'a>(weights: &'a [i64], fallback: &'a [i64]) -> &'a [i64] {
    if any_weight(weights) { weights } else { fallback }
}

/// `total` in proportion to `weights`, in whole cents that add up to `total`. Some weight must be positive.
fn apportion(total: i64, weights: &[i64]) -> Vec<i64> {
    let sum: i128 = weights.iter().map(|weight| i128::from(*weight)).sum();
    let (mut cumulative, mut given) = (0_i128, 0_i128);
    weights
        .iter()
        .map(|weight| {
            cumulative += i128::from(*weight);
            let up_to = i128::from(total) * cumulative / sum;
            let share = up_to - given;
            given = up_to;
            // No share is larger than the total, which is an i64.
            share as i64
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{apportion, split_amounts};

    #[test]
    fn a_partly_paid_invoice_keeps_each_case_amount_exact() {
        let parts = split_amounts(585_000, 250_000, &[360_000, 225_000], &[0, 0]);
        assert_eq!(parts, vec![(360_000, 153_846), (225_000, 96_154)]);
    }

    #[test]
    fn a_reimbursement_follows_its_settlement_allocations() {
        let parts = split_amounts(30_000, 15_000, &[10_000, 20_000], &[10_000, 5_000]);
        assert_eq!(parts, vec![(10_000, 10_000), (20_000, 5_000)]);
    }

    #[test]
    fn shares_add_up_to_the_total_to_the_cent() {
        assert_eq!(apportion(100, &[1, 1, 1]), vec![33, 33, 34]);
        assert_eq!(apportion(93_850, &[60_000, 40_000]), vec![56_310, 37_540]);
        assert_eq!(apportion(1, &[0, 5]), vec![0, 1]);
        assert_eq!(apportion(0, &[3, 7]), vec![0, 0]);
    }
}
