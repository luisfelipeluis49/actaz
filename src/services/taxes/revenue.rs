use laravel::db;
use laravel::time::civil::Date;

use super::calc;
use super::computation::Credits;

#[derive(Clone, Debug, Default)]
pub(super) struct Revenue {
    pub(super) gross_cents: i64,
    pub(super) credits: Credits,
}

/// Revenue and withholdings of `[from, until)`. Reimbursements, client funds, transfers and personal items never count.
pub(super) async fn revenue(firm_id: i64, basis: &str, from: Date, until: Date) -> laravel::Result<Revenue> {
    let (from, until) = (from.to_string(), until.to_string());
    if basis == "caixa" {
        cash_revenue(firm_id, from, until).await
    } else {
        accrual_revenue(firm_id, from, until).await
    }
}

/// Cash basis: the money received plus the withholdings of the invoices settled within the period.
async fn cash_revenue(firm_id: i64, from: String, until: String) -> laravel::Result<Revenue> {
    let received = cash_received(firm_id, from.clone(), until.clone()).await?;
    let (credits, typed_cents) = cash_withholdings(firm_id, from, until).await?;
    let withheld = credits.irrf_cents + credits.csll_cents + credits.csrf_cents + credits.iss_cents + typed_cents;
    Ok(Revenue {
        gross_cents: received + withheld,
        credits,
    })
}

/// Cash received in the period, net of reversals and without reimbursements.
async fn cash_received(firm_id: i64, from: String, until: String) -> laravel::Result<i64> {
    let received = db::query!(
            "SELECT COALESCE(sum(CASE WHEN e.direction = 'entrada' THEN e.amount_cents ELSE -e.amount_cents END), 0)::bigint
             FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
             WHERE e.firm_id = {firm_id} AND e.occurred_on >= {from}::date AND e.occurred_on < {until}::date
               AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    Ok(received)
}

/// Withholdings of the invoices settled within the period, shared out per settled part of their fee title. The second
/// number is what people typed: it is revenue that never came in as cash, but no credit, because ActaZ does not know
/// which taxes it is made of.
async fn cash_withholdings(firm_id: i64, from: String, until: String) -> laravel::Result<(Credits, i64)> {
    // The cash received is net of the withholdings. Each settled part of an invoice's fee title carries the same
    // share of the withheld amounts, taken from the cumulative settled total so the parts add up exactly.
    let invoices = db::query!(
            "SELECT i.irrf_cents, i.csll_cents, i.csrf_cents, i.iss_cents, COALESCE(i.typed_withheld_cents, 0), t.amount_cents AS fee_net,
                COALESCE(sum(ev.principal) FILTER (WHERE ev.d < {from}::date), 0)::bigint AS settled_before,
                COALESCE(sum(ev.principal) FILTER (WHERE ev.d < {until}::date), 0)::bigint AS settled_until
             FROM invoices i
             JOIN finance_titles t ON t.firm_id = i.firm_id AND t.id = i.receivable_title_id
             LEFT JOIN LATERAL (
                SELECT e.occurred_on AS d, s.principal_cents AS principal
                  FROM finance_title_settlements s JOIN finance_entries e ON e.firm_id = s.firm_id AND e.id = s.entry_id
                 WHERE s.firm_id = i.firm_id AND s.title_id = i.receivable_title_id
                UNION ALL
                SELECT r.occurred_on, -s.principal_cents
                  FROM finance_title_settlements s JOIN finance_entries r ON r.firm_id = s.firm_id AND r.id = s.reversed_by_entry_id
                 WHERE s.firm_id = i.firm_id AND s.title_id = i.receivable_title_id
             ) ev ON TRUE
             WHERE i.firm_id = {firm_id} AND i.status = 'emitida' AND (i.irrf_cents + i.csll_cents + i.csrf_cents + i.iss_cents
                + COALESCE(i.typed_withheld_cents, 0)) > 0
             GROUP BY i.id, t.amount_cents"
        )
        .select_as::<(i64, i64, i64, i64, i64, i64, i64, i64)>()
        .await?;
    let mut credits = Credits::default();
    let mut typed_cents = 0;
    for (irrf, csll, csrf, iss, typed, fee_net, before, until_sum) in invoices {
        let part = |total: i64| {
            calc::round_div(i128::from(until_sum.max(0)) * i128::from(total), i128::from(fee_net))
                - calc::round_div(i128::from(before.max(0)) * i128::from(total), i128::from(fee_net))
        };
        credits.irrf_cents += part(irrf);
        credits.csll_cents += part(csll);
        credits.csrf_cents += part(csrf);
        credits.iss_cents += part(iss);
        typed_cents += part(typed);
    }
    Ok((credits, typed_cents))
}

/// Accrual basis: the gross revenue plus the withholdings of the invoices, by competence month.
async fn accrual_revenue(firm_id: i64, from: String, until: String) -> laravel::Result<Revenue> {
    let gross = accrual_gross(firm_id, from.clone(), until.clone()).await?;
    let credits = accrual_withholdings(firm_id, from, until).await?;
    Ok(Revenue {
        gross_cents: gross,
        credits,
    })
}

/// Gross revenue by competence month.
async fn accrual_gross(firm_id: i64, from: String, until: String) -> laravel::Result<i64> {
    // Same recognition as the accrual book: invoices by competence, titles without an issued invoice, and entries
    // that are not settlements of a title.
    let gross = db::query!(
            "SELECT (
                COALESCE((SELECT sum(CASE WHEN e.direction = 'entrada' THEN e.amount_cents ELSE -e.amount_cents END)
                   FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
                  WHERE e.firm_id = {firm_id} AND e.competence_month >= {from}::date AND e.competence_month < {until}::date
                    AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'
                    AND NOT EXISTS (SELECT 1 FROM finance_title_settlements s
                                     WHERE s.firm_id = e.firm_id AND (s.entry_id = e.id OR s.reversed_by_entry_id = e.id))), 0)
              + COALESCE((SELECT sum(i.gross_cents) FROM invoices i
                  WHERE i.firm_id = {firm_id} AND i.status = 'emitida'
                    AND i.competence_month >= {from}::date AND i.competence_month < {until}::date), 0)
              + COALESCE((SELECT sum(t.amount_cents) FROM finance_titles t
                   JOIN finance_categories c ON c.firm_id = t.firm_id AND c.id = t.category_id
                  WHERE t.firm_id = {firm_id} AND t.kind = 'receber' AND t.status <> 'cancelado'
                    AND t.competence_month >= {from}::date AND t.competence_month < {until}::date
                    AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'
                    AND NOT EXISTS (SELECT 1 FROM invoices i
                                     WHERE i.firm_id = t.firm_id AND i.receivable_title_id = t.id AND i.status = 'emitida')), 0)
             )::bigint"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    Ok(gross)
}

/// Withholdings of the issued invoices by competence month.
async fn accrual_withholdings(firm_id: i64, from: String, until: String) -> laravel::Result<Credits> {
    let (irrf, csll, csrf, iss) = db::query!(
        "SELECT COALESCE(sum(irrf_cents), 0)::bigint, COALESCE(sum(csll_cents), 0)::bigint,
                COALESCE(sum(csrf_cents), 0)::bigint, COALESCE(sum(iss_cents), 0)::bigint
             FROM invoices WHERE firm_id = {firm_id} AND status = 'emitida'
               AND competence_month >= {from}::date AND competence_month < {until}::date"
    )
    .select_one_as::<(i64, i64, i64, i64)>()
    .await?
    .unwrap_or((0, 0, 0, 0));
    Ok(Credits {
        irrf_cents: irrf,
        csll_cents: csll,
        csrf_cents: csrf,
        iss_cents: iss,
    })
}

/// What the revenue and the credits of a period cannot show, as warning codes: an invoice whose PIS, COFINS and CSLL
/// were never calculated, and one whose federal withholding was typed, so the kind of each tax is not known. An invoice
/// belongs to the period in which it was received (cash) or to its competence (accrual).
pub(super) async fn withholding_warnings(
    firm_id: i64,
    basis: &str,
    from: Date,
    until: Date,
) -> laravel::Result<Vec<&'static str>> {
    let (from, until, cash) = (from.to_string(), until.to_string(), basis == "caixa");
    let (missing, typed) = db::query!(
        "SELECT COALESCE(bool_or(i.typed_withheld_cents IS NULL), false),
                COALESCE(bool_or(i.typed_withheld_cents IS NOT NULL), false)
           FROM invoices i WHERE i.firm_id = {firm_id} AND i.status = 'emitida' AND NOT i.contributions_calculated
            AND CASE WHEN {cash} THEN EXISTS (
                    SELECT 1 FROM finance_title_settlements s JOIN finance_entries e ON e.firm_id = s.firm_id AND e.id = s.entry_id
                     WHERE s.firm_id = i.firm_id AND s.title_id = i.receivable_title_id AND s.reversed_by_entry_id IS NULL
                       AND e.occurred_on >= {from}::date AND e.occurred_on < {until}::date)
                ELSE i.competence_month >= {from}::date AND i.competence_month < {until}::date END"
    )
    .select_one_as::<(bool, bool)>()
    .await?
    .unwrap_or_default();
    let found = [(missing, "retencao_nao_calculada"), (typed, "retencao_digitada")];
    Ok(found
        .into_iter()
        .filter_map(|(found, code)| found.then_some(code))
        .collect())
}

/// First competence month with any revenue, to tell whether the 12 months before a period are fully known.
pub(super) async fn first_revenue_month(firm_id: i64) -> laravel::Result<Option<Date>> {
    let first = db::query!(
        "SELECT LEAST(
            (SELECT min(e.competence_month) FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
              WHERE e.firm_id = {firm_id} AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'),
            (SELECT min(i.competence_month) FROM invoices i WHERE i.firm_id = {firm_id} AND i.status = 'emitida'),
            (SELECT min(t.competence_month) FROM finance_titles t WHERE t.firm_id = {firm_id} AND t.kind = 'receber' AND t.status <> 'cancelado')
         )::text"
    )
    .scalar::<Option<String>>()
    .await?
    .flatten();
    Ok(first.and_then(|value| value.parse::<Date>().ok()))
}
