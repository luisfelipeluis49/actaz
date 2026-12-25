//! "Finanças" (#438): how the office is doing and what needs attention today. Every figure comes from the
//! service of the screen it links to; no case or client is named here.
use std::collections::BTreeMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde_json::{Value, json};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, User};
use crate::services::{bank_reconciliation, finance, finance_books, finance_collection};

/// How far ahead "due soon" looks.
const SOON_DAYS: i64 = 7;
/// The cash flow page's default period, before and after today.
const FLOW_PAST_DAYS: i64 = 30;
const FLOW_AHEAD_DAYS: i64 = 90;

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let soon = shifted(today, SOON_DAYS)?;
    let since = shifted(today, -FLOW_PAST_DAYS)?;
    let balances = finance::title_balances(ctx.firm.id, today, soon).await?;
    let older = finance::older_forecast_titles(ctx.firm.id, since).await?;
    let (cash, flow) = cash_blocks(ctx.firm.id, today).await?;
    let pending_lines = bank_reconciliation::pending_by_account(ctx.firm.id).await?;
    let month = finance_books::month_result(ctx.firm.id, &today.to_string()[..7]).await?;
    let aging = aging_block(ctx.firm.id, today).await?;
    Ok(inertia::render(
        "Erp/Adm/Finances",
        props! {
            firm => ctx.firm,
            today => today.to_string(),
            soon => soon.to_string(),
            receivable => balance_of(&balances, &older, "receber"),
            payable => balance_of(&balances, &older, "pagar"),
            cash => cash,
            flow => flow,
            pending_lines => pending_lines,
            month => month,
            aging => aging,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

fn shifted(day: Date, days: i64) -> laravel::Result<Date> {
    day.checked_add(days.days()).map_err(|_| laravel::abort(500))
}

/// Today's cash and the forecast, over the cash flow page's default period so both show the same numbers.
async fn cash_blocks(firm_id: i64, today: Date) -> laravel::Result<(Value, Value)> {
    let from = shifted(today, -FLOW_PAST_DAYS)?.to_string();
    let until = shifted(today, FLOW_AHEAD_DAYS)?.to_string();
    let rows = finance_collection::cash_flow(firm_id, &from, &until, "day", None).await?;
    let held = finance_collection::current_account_balance(firm_id, None, today)
        .await?
        .to_string();
    let forecast = rows
        .last()
        .map_or_else(|| held.clone(), |row| row.running_balance_cents.clone());
    let cash = json!({"today_cents":held,"forecast_cents":forecast,"until":until});
    let filters = json!({"from":from,"until":until,"grouping":"day","account_id":null});
    Ok((cash, json!({"rows":rows,"filters":filters})))
}

fn balance_of(balances: &[finance::TitleBalance], older: &BTreeMap<String, i64>, kind: &str) -> Value {
    let empty = finance::TitleBalance::default();
    let balance = balances.iter().find(|row| row.kind == kind).unwrap_or(&empty);
    json!({
        "open_cents":balance.open_cents.to_string(),"open_count":balance.open_count,
        "overdue_cents":balance.overdue_cents.to_string(),"overdue_count":balance.overdue_count,
        "soon_cents":balance.soon_cents.to_string(),"soon_count":balance.soon_count,
        "older_count":older.get(kind).copied().unwrap_or(0),
    })
}

/// The delinquency page's ranges, as sums only.
async fn aging_block(firm_id: i64, today: Date) -> laravel::Result<BTreeMap<&'static str, String>> {
    let totals = finance_collection::aging_totals(firm_id, today).await?;
    Ok(totals
        .into_iter()
        .map(|(bucket, cents)| (bucket, cents.to_string()))
        .collect())
}
