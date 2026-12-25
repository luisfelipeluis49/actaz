//! The end of the cash basis of the Simples Nacional. A firm that used it in 2026 adds to the base of December 2026 what
//! it had not received by 2026-12-31 (Resolução CGSN 140/2018, art. 144-C, added by Resolução CGSN 196/2026).

use laravel::db;
use laravel::time::civil::Date;
use serde::Serialize;

use super::calc;
use super::{FirmFiscal, REGIME_SIMPLES, cents_str, profile};

#[derive(Clone, Debug, Serialize)]
pub struct Unreceived2026 {
    /// What ActaZ knows of services up to December 2026 that was not received in 2026.
    #[serde(with = "cents_str")]
    pub cents: i64,
    /// The firm is still set to the cash basis. A firm that already changed the setting may have used it in 2026.
    pub cash_basis: bool,
    /// When the DAS of December 2026 is due.
    pub das_due_on: Option<String>,
}

/// What the page of `month` says to a Simples Nacional firm about it. `None` when it does not concern the firm.
///
/// This is apart from the estimate, because December 2026 and the first months of 2027 have none. ActaZ keeps no history
/// of the recognition setting, so a firm that already moved to accrual is told too when there is an amount.
pub async fn unreceived_2026(
    firm_id: i64,
    fiscal: &FirmFiscal,
    month: Date,
) -> laravel::Result<Option<Unreceived2026>> {
    if fiscal.regime != Some(REGIME_SIMPLES) || month.year() > 2027 {
        return Ok(None);
    }
    let cents = open_titles(firm_id).await? + later_entries(firm_id).await?;
    let cash_basis = fiscal.revenue_recognition == "caixa";
    if cents == 0 && !cash_basis {
        return Ok(None);
    }
    let december = Date::constant(2026, 12, 1);
    let due = calc::due_date(december, profile(firm_id).await?.das_due_day);
    Ok(Some(Unreceived2026 {
        cents,
        cash_basis,
        das_due_on: due.map(|date| date.to_string()),
    }))
}

/// What was still open on 2026-12-31 of the revenue titles up to December 2026, with the taxes that the client of an
/// invoice withholds, which the title does not hold.
async fn open_titles(firm_id: i64) -> laravel::Result<i64> {
    let titles = db::query!(
        "SELECT t.amount_cents,
            COALESCE(i.irrf_cents + i.csll_cents + i.csrf_cents + i.iss_cents + COALESCE(i.typed_withheld_cents, 0), 0)::bigint,
            COALESCE((SELECT sum(s.principal_cents) FROM finance_title_settlements s
                JOIN finance_entries e ON e.firm_id = s.firm_id AND e.id = s.entry_id
                LEFT JOIN finance_entries r ON r.firm_id = s.firm_id AND r.id = s.reversed_by_entry_id
                WHERE s.firm_id = t.firm_id AND s.title_id = t.id AND e.occurred_on < DATE '2027-01-01'
                  AND (r.id IS NULL OR r.occurred_on >= DATE '2027-01-01')), 0)::bigint
         FROM finance_titles t
         JOIN finance_categories c ON c.firm_id = t.firm_id AND c.id = t.category_id
         LEFT JOIN invoices i ON i.firm_id = t.firm_id AND i.receivable_title_id = t.id AND i.status = 'emitida'
         WHERE t.firm_id = {firm_id} AND t.kind = 'receber' AND t.status <> 'cancelado'
           AND t.competence_month < DATE '2027-01-01' AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'"
    )
    .select_as::<(i64, i64, i64)>()
    .await?;
    Ok(titles
        .into_iter()
        .map(|(net, withheld, settled)| {
            let received = calc::round_div(i128::from(settled) * i128::from(withheld), i128::from(net));
            (net - settled).max(0) + (withheld - received).max(0)
        })
        .sum())
}

/// Revenue up to December 2026 that came in later and has no title.
async fn later_entries(firm_id: i64) -> laravel::Result<i64> {
    let cents = db::query!(
        "SELECT COALESCE(sum(e.amount_cents), 0)::bigint FROM finance_entries e
         JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
         WHERE e.firm_id = {firm_id} AND e.direction = 'entrada' AND e.reverses_entry_id IS NULL
           AND e.competence_month < DATE '2027-01-01' AND e.occurred_on >= DATE '2027-01-01'
           AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'
           AND NOT EXISTS (SELECT 1 FROM finance_entries r WHERE r.firm_id = e.firm_id AND r.reverses_entry_id = e.id)
           AND NOT EXISTS (SELECT 1 FROM finance_title_settlements s
                            WHERE s.firm_id = e.firm_id AND (s.entry_id = e.id OR s.reversed_by_entry_id = e.id))"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    Ok(cents)
}
