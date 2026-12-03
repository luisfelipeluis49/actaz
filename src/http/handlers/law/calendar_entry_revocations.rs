use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::handlers::law::calendar_entries::{INDEX_PATH, required_reason};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::calendar_entry::CalendarEntryStatus;
use crate::models::{CalendarEntry, CalendarEntryPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct RevocationInput {
    #[validate(max_length(1000).message("Use no máximo :max caracteres."))]
    pub reason: Option<String>,
}

/// Revokes a firm entry with a new revision. Global reference data is read-only (403); other firms' entries are 404.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(entry_id): Params<i64>,
    Valid(input): Valid<RevocationInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let entry = CalendarEntry::find_visible(ctx.firm.id, entry_id).await?;
    user.authorize(CalendarEntryPolicy::update, &entry).await?;
    if entry.status != CalendarEntryStatus::Active {
        return Err(laravel::abort(404));
    }

    let reason = required_reason(input.reason, "reason")?;
    entry.revoke(&user, reason).await?;

    Ok(Redirect::to(INDEX_PATH).with(
        "status",
        "Entrada revogada. Prazos afetados aguardam revisão em Prazos.",
    ))
}
