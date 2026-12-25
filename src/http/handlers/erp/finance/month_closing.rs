//! "Fechamento do mês" (#519, ADR 0100).
use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::time::civil::Date;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, Firm, FirmPolicy, TaxPolicy, User};
use crate::services::crm_funnel::field_error;
use crate::services::month_closing;
use crate::services::taxes;

use super::*;

const CLOSING_PATH: &str = "/erp/financeiro/fechamento";

#[laravel::query]
pub(super) struct ClosingQuery {
    month: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
struct CloseInput {
    month: String,
    /// The figures that the person saw.
    digest: String,
}

#[laravel::input]
#[validate(authenticated)]
struct ReopenInput {
    month: String,
    reason: String,
}

/// Closing freezes the tax estimate too, so a firm that has one asks for both rights.
async fn may_close(user: &User, firm_id: i64) -> laravel::Result<bool> {
    if !FinancePolicy::manage(user, firm_id).await {
        return Ok(false);
    }
    let has_estimate = taxes::firm_fiscal(firm_id).await?.regime.is_some();
    Ok(!has_estimate || TaxPolicy::manage(user, firm_id).await)
}

fn month_or_error(value: &str) -> laravel::Result<Date> {
    taxes::parse_month(value).ok_or_else(|| field_error("month", "Escolha um mês válido."))
}

/// An unknown or unfinished month shows the last one that ended.
fn shown_month(query: &ClosingQuery, months: &[month_closing::MonthRow]) -> laravel::Result<Date> {
    let current = taxes::current_month()?;
    let asked = query.month.as_deref().and_then(taxes::parse_month);
    if let Some(month) = asked.filter(|month| *month < current) {
        return Ok(month);
    }
    let last = months.first().and_then(|row| taxes::parse_month(&row.month));
    last.ok_or_else(|| laravel::abort(500))
}

pub(super) async fn show_month_closing(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<ClosingQuery>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(FinancePolicy::view, firm_id).await?;
    let months = month_closing::months(firm_id).await?;
    let mut review = month_closing::review(firm_id, shown_month(&query, &months)?).await?;
    let can_view_taxes = TaxPolicy::view(&user, firm_id).await;
    if !can_view_taxes {
        review.estimate = None;
    }
    Ok(inertia::render(
        "Erp/Finance/MonthClosing",
        props! {
            months => months,
            review => review,
            history => month_closing::history(firm_id).await?,
            can_view_taxes => can_view_taxes,
            can_close => may_close(&user, firm_id).await?,
            can_reopen => FirmPolicy::manage_site_identity(&user, &ctx.firm).await,
            firm => ctx.firm,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub(super) async fn close_month(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    if !may_close(&user, ctx.firm.id).await? {
        return Err(laravel::abort(403));
    }
    let input: CloseInput = request.validate().await?;
    let month = month_or_error(&input.month)?;
    month_closing::close(ctx.firm.id, user.id, month, input.digest.trim()).await?;
    Ok(back_to(month, "fechado"))
}

pub(super) async fn reopen_month(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    ensure_administrator(&user, &ctx.firm).await?;
    let input: ReopenInput = request.validate().await?;
    let month = month_or_error(&input.month)?;
    month_closing::reopen(ctx.firm.id, user.id, month, &input.reason).await?;
    Ok(back_to(month, "reaberto"))
}

async fn ensure_administrator(user: &User, firm: &Firm) -> laravel::Result<()> {
    if FirmPolicy::manage_site_identity(user, firm).await {
        return Ok(());
    }
    Err(laravel::abort(403))
}

fn back_to(month: Date, state: &str) -> Redirect {
    let label = taxes::month_label(month);
    let name = crate::services::finance::month_name(&month.to_string());
    Redirect::to(format!("{CLOSING_PATH}?month={label}")).with("status", format!("O mês de {name} foi {state}."))
}
