use laravel::auth::Authenticated;
use laravel::inertia::Page;
use laravel::prelude::*;

use crate::http::handlers::law::calendar_entries::{CalendarEntryInput, entry_fields, outage_fields, render_form};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{CalendarEntry, CalendarEntryPolicy, User};

pub const SUGGESTIONS_PATH: &str = "/erp/juridico/calendario/sugestoes";

/// The entry form prefilled from the suggestion, so the reviewer can fix scope, type and records before approving.
pub async fn create(Authenticated(user): Authenticated<User>, Params(entry_id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let suggestion = CalendarEntry::find_visible(ctx.firm.id, entry_id).await?;
    user.authorize(CalendarEntryPolicy::review_suggestion, &suggestion)
        .await?;

    render_form(ctx, "approve", Some(suggestion), Vec::new()).await
}

/// Approves the suggestion for this firm only; global suggestions stay untouched for other firms.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(entry_id): Params<i64>,
    Valid(input): Valid<CalendarEntryInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let suggestion = CalendarEntry::find_visible(ctx.firm.id, entry_id).await?;
    user.authorize(CalendarEntryPolicy::review_suggestion, &suggestion)
        .await?;

    let fields = entry_fields(&input).await?;
    suggestion
        .approve_for_firm_with_outage(ctx.firm.id, &user, fields, outage_fields(&input))
        .await?;

    Ok(Redirect::to(SUGGESTIONS_PATH).with("status", "Sugestão aprovada para o escritório."))
}
