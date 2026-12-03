use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::handlers::law::calendar_suggestion_approvals::SUGGESTIONS_PATH;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{CalendarEntry, CalendarEntryPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct RejectionInput {
    #[validate(max_length(1000).message("Use no máximo :max caracteres."))]
    pub reason: Option<String>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(entry_id): Params<i64>,
    Valid(input): Valid<RejectionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let suggestion = CalendarEntry::find_visible(ctx.firm.id, entry_id).await?;
    user.authorize(CalendarEntryPolicy::review_suggestion, &suggestion)
        .await?;

    let reason = input.reason.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
    suggestion.reject_for_firm(ctx.firm.id, &user, reason).await?;

    Ok(Redirect::to(SUGGESTIONS_PATH).with("status", "Sugestão rejeitada."))
}
