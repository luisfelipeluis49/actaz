//! Which titles the cash forecast counts, in one place: the forecast itself, the overview's older titles
//! and the titles page's "only what enters the forecast" filter all ask here.

use std::collections::BTreeMap;

use laravel::db;
use laravel::time::civil::Date;

/// Category natures that are neither income nor expense: the forecast never counts their titles, nor the entries that
/// have happened. (An entry dated after today moves the balance of the accounts instead: see `cash_flow`.) A title can have no
/// other nature outside it: the database requires `despesa` to pay and `receita` to receive, apart from the
/// sucumbência held for others.
pub const OUTSIDE_FORECAST: [&str; 2] = ["transferencia", "passivo_terceiros"];

/// Whether an open title of this category nature is part of the forecast's expected money.
pub fn in_forecast(nature: &str) -> bool {
    !OUTSIDE_FORECAST.contains(&nature)
}

/// How many open titles due before `since` the forecast would count if they were in its period, by kind.
pub async fn older_forecast_titles(firm_id: i64, since: Date) -> laravel::Result<BTreeMap<String, i64>> {
    let outside = OUTSIDE_FORECAST.to_vec();
    Ok(db::query!(
        "SELECT t.kind, count(*) FROM finance_titles t
         JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
         WHERE t.firm_id={firm_id} AND t.status IN ('aberto','parcial') AND t.due_on<{since}
           AND c.nature NOT IN ({...outside})
         GROUP BY t.kind"
    )
    .select_as::<(String, i64)>()
    .await?
    .into_iter()
    .collect())
}
