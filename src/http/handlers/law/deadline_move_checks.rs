//! A deadline whose publication went to another case (#519): what its page asks, and the answer "it stays here".

use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline_workflow::find_visible;
use crate::models::{Deadline, DeadlinePolicy, LegalCase, Publication, PublicationDeadline, PublicationPolicy, User};
use crate::services::publications::inbox::show_path;
use crate::services::publications::moved_deadlines::confirm_stays;

/// What the page of the deadline says. It never names the other case.
#[derive(Serialize)]
pub struct MovedPublication {
    /// The full warning; a filed or met deadline only says that the portal holds it back.
    warns: bool,
    held_from_portal: bool,
    /// The publication, for someone who may open it: there the deadline of its new case is made.
    publication_href: Option<String>,
    can_confirm: bool,
}

pub async fn moved_publication(user: &User, deadline: &Deadline) -> laravel::Result<Option<MovedPublication>> {
    if deadline.cancelled_at.is_some() || !deadline.has_moved_publication().await? {
        return Ok(None);
    }
    let warns = deadline.warns_of_moved_publication();
    if !warns && !deadline.portal_visible {
        return Ok(None);
    }
    Ok(Some(MovedPublication {
        warns,
        held_from_portal: deadline.portal_visible,
        publication_href: publication_href(user, deadline).await?,
        can_confirm: DeadlinePolicy::change(user, deadline).await,
    }))
}

async fn publication_href(user: &User, deadline: &Deadline) -> laravel::Result<Option<String>> {
    let moved = PublicationDeadline::query()
        .filter(
            PublicationDeadline::firm_id.eq(deadline.firm_id)
                & PublicationDeadline::deadline_id.eq(deadline.id)
                & PublicationDeadline::moved_at.is_not_null(),
        )
        .select_column(PublicationDeadline::publication_id);
    let publications = Publication::query()
        .filter(Publication::firm_id.eq(deadline.firm_id) & Publication::id.is_in(moved))
        .order_by(Publication::id.desc())
        .get()
        .await?;
    for publication in publications {
        let sees_case = LegalCase::can_view_id(user.id, deadline.firm_id, publication.legal_case_id).await?;
        if sees_case && PublicationPolicy::view(user, &publication).await {
            return Ok(Some(show_path(publication.id)));
        }
    }
    Ok(None)
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (deadline, _) = find_visible(&user, ctx.firm.id, deadline_id).await?;
    user.authorize(DeadlinePolicy::change, &deadline).await?;
    confirm_stays(&deadline, &user).await?;
    Ok(Redirect::to(format!("/erp/juridico/prazos/{}", deadline.id)).with("status", "Prazo conferido neste processo."))
}
