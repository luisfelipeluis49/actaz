//! Linking a publication to a case by hand.

use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use super::{find_visible_case, find_visible_publication};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::publication::{MATCH_MANUAL, STATUS_MATCHED, STATUS_PROCESSED, STATUS_UNMATCHED};
use crate::models::{Deadline, LegalCase, Publication, PublicationPolicy, User, record_activity};
use crate::services::case_act_explanations::withdraw_moved_publication;
use crate::services::publications::import::SUBJECT_TYPE;
use crate::services::publications::inbox::show_path;
use crate::services::publications::moved_deadlines::{ensure_seen, follow_case, lock_linked, tell_left_behind};

#[laravel::input]
#[validate(authenticated)]
pub struct LinkInput {
    #[validate(required.message("Selecione o processo."))]
    pub legal_case_id: i64,
    /// The open deadlines the page showed as staying behind (#519).
    #[serde(default)]
    pub seen_deadlines: Vec<i64>,
}

/// The former case and the open deadlines left on another one.
struct Linked {
    previous_case_id: Option<i64>,
    left_behind: Vec<Deadline>,
}

/// Runs in one transaction: a client never reads what was written for the client of the former case.
async fn link_case(
    publication: &mut Publication,
    legal_case: &LegalCase,
    user_id: i64,
    seen: &[i64],
) -> laravel::Result<Linked> {
    let linked = lock_linked(publication).await?;
    *publication = locked_publication(publication, user_id).await?;
    let previous_case_id = publication.legal_case_id;
    let moved = previous_case_id != Some(legal_case.id);
    if moved {
        ensure_seen(user_id, publication, legal_case.id, seen).await?;
    }
    let status = status_after(publication, &linked, legal_case.id);
    withdraw_moved_publication(publication.firm_id, publication.id, legal_case.id).await?;
    update!(publication {
        legal_case_id: Some(legal_case.id),
        match_reason: Some(MATCH_MANUAL.to_string()),
        matched_by_user_id: Some(user_id),
        status: status,
    })
    .await?;
    let left_behind = match moved {
        true => follow_case(publication, linked, legal_case.id).await?,
        false => Vec::new(),
    };
    // Linking to (or away from) a sealed case encrypts (or decrypts) the publication (#28).
    publication.sync_sealing().await?;
    Ok(Linked {
        previous_case_id,
        left_behind,
    })
}

/// The row under its lock, if the user may still see where it is now.
async fn locked_publication(publication: &Publication, user_id: i64) -> laravel::Result<Publication> {
    let locked = Publication::query()
        .filter(Publication::id.eq(publication.id) & Publication::firm_id.eq(publication.firm_id))
        .lock_for_update()
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !LegalCase::can_view_id(user_id, locked.firm_id, locked.legal_case_id).await? {
        return Err(laravel::abort(404));
    }
    Ok(locked)
}

/// A publication is processed when a deadline of the case it goes to came from it. One that leaves its deadlines
/// behind waits in the inbox again.
fn status_after(publication: &Publication, linked: &[Deadline], case_id: i64) -> String {
    let status = publication.status.as_str();
    if status == STATUS_UNMATCHED {
        return STATUS_MATCHED.to_string();
    }
    if linked.is_empty() || !(status == STATUS_MATCHED || status == STATUS_PROCESSED) {
        return status.to_string();
    }
    let answered = linked
        .iter()
        .any(|d| d.legal_case_id == case_id && d.cancelled_at.is_none());
    match answered {
        true => STATUS_PROCESSED.to_string(),
        false => STATUS_MATCHED.to_string(),
    }
}

async fn reindex_if_readable(publication: &Publication, firm_id: i64) {
    if publication.sealed_content.is_some() || publication.status == "discarded" {
        return;
    }
    let _ = laravel::queue::dispatch(crate::jobs::IndexRagSource {
        firm_id,
        source_type: crate::models::rag_chunk::SOURCE_PUBLICATION.to_string(),
        source_id: publication.id,
    })
    .await;
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<LinkInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut publication = find_visible_publication(&user, ctx.firm.id, id).await?;
    user.authorize(PublicationPolicy::manage, &publication).await?;

    let Some(legal_case) = find_visible_case(user.id, ctx.firm.id, input.legal_case_id).await? else {
        let mut errors = InvalidInput::new();
        errors.add("legal_case_id", "Selecione um processo do escritório.");
        return Err(errors.into());
    };

    let seen = &input.seen_deadlines;
    let linked =
        db::transaction(async |_| Box::pin(link_case(&mut publication, &legal_case, user.id, seen)).await).await?;
    reindex_if_readable(&publication, ctx.firm.id).await;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "publication.linked",
        Some(SUBJECT_TYPE),
        Some(publication.id),
        json!({ "legal_case_id": legal_case.id, "previous_legal_case_id": linked.previous_case_id }),
    )
    .await?;
    tell_left_behind(publication.id, &linked.left_behind, Some(user.id)).await?;

    Ok(Redirect::to(show_path(publication.id)).with("status", "Publicação vinculada ao processo."))
}
