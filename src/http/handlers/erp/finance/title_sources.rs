//! What made a title: one of an invoice or of a fee event is cancelled there and not here (#519).

use std::collections::HashSet;

use laravel::db;
use serde::Serialize;

use super::title_duties::visible_cases;
use crate::services::finance::FinanceTitle;

/// An open title that an invoice or a fee event made. The server cancels it only together with that one.
#[derive(Debug, Serialize)]
pub(super) struct LinkedTitle {
    title_id: i64,
    /// `fatura` or `honorario`.
    source: &'static str,
    /// Where to cancel it; `None` when this user may not open the case.
    href: Option<String>,
}

pub(super) async fn linked_titles(
    firm_id: i64,
    user_id: i64,
    titles: &[FinanceTitle],
) -> laravel::Result<Vec<LinkedTitle>> {
    let open = titles
        .iter()
        .filter(|title| matches!(title.status.as_str(), "aberto" | "parcial"));
    let ids: Vec<i64> = open.map(|title| title.id).collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut linked = of_invoices(firm_id, ids.clone()).await?;
    linked.extend(of_fee_events(firm_id, user_id, ids).await?);
    Ok(linked)
}

async fn of_invoices(firm_id: i64, ids: Vec<i64>) -> laravel::Result<Vec<LinkedTitle>> {
    let rows = db::query!(
        "SELECT t.id, i.invoice_number FROM finance_titles t
         JOIN invoices i ON i.firm_id = t.firm_id AND t.id IN (i.receivable_title_id, i.expense_receivable_title_id)
         WHERE t.firm_id = {firm_id} AND t.id IN ({...ids}) ORDER BY t.id"
    )
    .select_as::<(i64, Option<String>)>()
    .await?;
    let linked = rows.into_iter().map(|(title_id, number)| LinkedTitle {
        title_id,
        source: "fatura",
        href: number.map(|number| format!("/erp/financeiro/faturamento?q={number}")),
    });
    Ok(linked.collect())
}

async fn of_fee_events(firm_id: i64, user_id: i64, ids: Vec<i64>) -> laravel::Result<Vec<LinkedTitle>> {
    let rows = db::query!(
        "SELECT et.finance_title_id, e.legal_case_id FROM case_fee_event_titles et
         JOIN case_fee_events e ON e.firm_id = et.firm_id AND e.id = et.event_id
         WHERE et.firm_id = {firm_id} AND et.finance_title_id IN ({...ids}) ORDER BY et.finance_title_id"
    )
    .select_as::<(i64, i64)>()
    .await?;
    let cases: HashSet<i64> = rows.iter().map(|&(_, case_id)| case_id).collect();
    let visible = visible_cases(firm_id, user_id, &cases).await?;
    let way = |case_id: i64| format!("/erp/juridico/cases/{case_id}/honorarios");
    let linked = rows.into_iter().map(|(title_id, case_id)| LinkedTitle {
        title_id,
        source: "honorario",
        href: visible.contains(&case_id).then(|| way(case_id)),
    });
    Ok(linked.collect())
}
