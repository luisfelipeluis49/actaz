//! Flagging of the open deadlines derived from a publication that the source later cancelled or changed (#27).

use laravel::model::{create, update};
use serde_json::json;

use crate::models::publication_review::{DEADLINE_SUBJECT, KIND_CANCELLED, KIND_CHANGED, STATUS_PENDING};
use crate::models::{Deadline, Publication, PublicationDeadline, PublicationReview, record_activity};
use crate::services::notifications::events::notify_publication_review;

/// Flags every open deadline created from `publication` after the source cancelled it or changed its content.
/// Called by the import (`refresh`) with the hash the row had before the change. System-level: no user, so it sees
/// every case of the firm; nothing here is shown to anyone. Returns the number of reviews opened or updated.
pub async fn flag_derived_deadlines(
    publication: &Publication,
    previous_sha256: &str,
    cancelled: bool,
) -> laravel::Result<usize> {
    let deadline_ids: Vec<i64> = PublicationDeadline::query()
        .filter(
            PublicationDeadline::firm_id.eq(publication.firm_id)
                & PublicationDeadline::publication_id.eq(publication.id),
        )
        .get()
        .await?
        .into_iter()
        .map(|link| link.deadline_id)
        .collect();
    if deadline_ids.is_empty() {
        return Ok(0);
    }

    let open_deadlines = Deadline::query()
        .filter(
            Deadline::firm_id.eq(publication.firm_id)
                & Deadline::id.is_in(&deadline_ids)
                & Deadline::completed_at.is_null()
                & Deadline::cancelled_at.is_null(),
        )
        .order_by(Deadline::id.asc())
        .get()
        .await?;

    let kind = if cancelled { KIND_CANCELLED } else { KIND_CHANGED };
    let mut flagged = 0;
    for deadline in open_deadlines {
        flag(publication, &deadline, previous_sha256, kind).await?;
        flagged += 1;
    }

    Ok(flagged)
}

async fn flag(
    publication: &Publication,
    deadline: &Deadline,
    previous_sha256: &str,
    kind: &str,
) -> laravel::Result<()> {
    let pending = PublicationReview::query()
        .filter(PublicationReview::deadline_id.eq(deadline.id) & PublicationReview::status.eq(STATUS_PENDING))
        .first()
        .await?;

    let (review, action, updated) = match pending {
        Some(review) => (
            refresh_pending_review(review, publication, kind).await?,
            "deadline.publication_review_updated",
            true,
        ),
        None => (
            open_review(publication, deadline, previous_sha256, kind).await?,
            "deadline.publication_review_opened",
            false,
        ),
    };

    log_flag_activity(deadline, publication, &review, action).await?;
    notify_publication_review(publication, deadline, &review, updated).await?;
    Ok(())
}

async fn log_flag_activity(
    deadline: &Deadline,
    publication: &Publication,
    review: &PublicationReview,
    action: &str,
) -> laravel::Result<()> {
    record_activity(
        Some(deadline.firm_id),
        None,
        action,
        Some(DEADLINE_SUBJECT),
        Some(deadline.id),
        json!({
            "review_id": review.id,
            "publication_id": publication.id,
            "kind": review.kind,
            "fatal_deadline": deadline.fatal_deadline,
        }),
    )
    .await?;
    Ok(())
}

/// Updates an open review in place; a cancellation outranks a content change, and the original "before" hash is kept.
async fn refresh_pending_review(
    mut review: PublicationReview,
    publication: &Publication,
    kind: &str,
) -> laravel::Result<PublicationReview> {
    let kind = if review.kind == KIND_CANCELLED {
        KIND_CANCELLED
    } else {
        kind
    };
    update!(review {
        kind: kind.to_string(),
        publication_id: publication.id,
        current_sha256: publication.content_sha256.clone(),
    })
    .await?;
    Ok(review)
}

async fn open_review(
    publication: &Publication,
    deadline: &Deadline,
    previous_sha256: &str,
    kind: &str,
) -> laravel::Result<PublicationReview> {
    let review = create!(PublicationReview {
        firm_id: deadline.firm_id,
        publication_id: publication.id,
        deadline_id: deadline.id,
        kind: kind.to_string(),
        status: STATUS_PENDING.to_string(),
        previous_sha256: previous_sha256.to_string(),
        current_sha256: publication.content_sha256.clone(),
        fatal_deadline_before: deadline.fatal_deadline,
    })
    .await?;
    Ok(review)
}
