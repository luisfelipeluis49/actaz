use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::http::handlers::law::calendar_entries::entry_row;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::calendar_entry::pending_suggestions;
use crate::models::court::court_options;
use crate::models::{CalendarEntryPolicy, User};

/// Suggestions inbox: imported (TJSP) and unverified seeded entries (TRF3) the firm has not decided on yet.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CalendarEntryPolicy::view_any, ctx.firm.id).await?;

    let courts = court_options().await?;
    let suggestions = pending_suggestions(ctx.firm.id)
        .await?
        .iter()
        .map(|e| entry_row(e, &courts))
        .collect::<laravel::Result<Vec<_>>>()?;
    let can_manage = CalendarEntryPolicy::create(&user, ctx.firm.id).await;

    Ok(inertia::render(
        "Erp/Law/Calendar/Suggestions",
        props! {
            firm => ctx.firm,
            suggestions => suggestions,
            can_manage => can_manage,
        },
    )
    .without_ssr())
}
