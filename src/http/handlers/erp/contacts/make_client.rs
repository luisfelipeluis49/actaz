//! "Tornar cliente": a lead whose case already has approved work to bill (#519).

use super::*;
use crate::models::contact::may_make_client;
use crate::services::contact_conversion;

pub(super) async fn make_client(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let contact = find_contact(ctx.firm.id, id).await?;
    if !may_make_client(&user, &ctx).await? {
        return Err(laravel::abort(403));
    }
    if contact.anonymized_at.is_some() {
        return Err(laravel::abort(404));
    }
    contact_conversion::make_client(ctx.firm.id, contact.id, &user).await?;
    let done = format!("{} agora é cliente.", contact.name);
    Ok(Redirect::back().with("status", done))
}
