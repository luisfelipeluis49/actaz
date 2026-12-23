//! "Faturamento por processo" (#438): each case's billing position, for who sees the firm's finances.
use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{CaseExpensePolicy, FinancePolicy, User};
use crate::services::case_billing;

#[laravel::query]
struct BillingQuery {
    client_id: Option<i64>,
    pending: Option<String>,
    q: Option<String>,
    page: Option<i64>,
}

pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let query: BillingQuery = request.query().await?;
    let can_manage = FinancePolicy::manage(&user, ctx.firm.id).await;
    let filters = filters_of(ctx.firm.id, &query, can_manage).await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let positions = case_billing::positions(ctx.firm.id, user.id, can_manage, today).await?;
    let page = usize::try_from(query.page.unwrap_or(1)).unwrap_or(1);
    let listing = case_billing::listing(positions, &filters, page, can_manage);
    let can_log_expenses = CaseExpensePolicy::log(&user, ctx.firm.id).await;
    Ok(inertia::render(
        "Erp/Law/Billing",
        props! {
            firm => ctx.firm,
            listing => listing,
            filters => json!({"client_id":filters.client_id,"pending":filters.pending.then_some("true"),"q":filters.search}),
            can_manage => can_manage,
            can_log_expenses => can_log_expenses,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

/// Another firm's client is a 404; "only with something to bill" means nothing to who cannot see it.
async fn filters_of(firm_id: i64, query: &BillingQuery, can_manage: bool) -> laravel::Result<case_billing::Filters> {
    if let Some(id) = query.client_id {
        db::query!("SELECT id FROM contacts WHERE firm_id={firm_id} AND id={id}")
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
    }
    Ok(case_billing::Filters {
        client_id: query.client_id,
        pending: can_manage && query.pending.as_deref() == Some("true"),
        search: query.q.as_deref().unwrap_or_default().chars().take(120).collect(),
    })
}
