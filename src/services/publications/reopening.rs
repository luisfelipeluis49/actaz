//! A publication whose deadline was cancelled by hand (#519).

use laravel::model::update;
use serde_json::json;

use crate::models::publication::{STATUS_MATCHED, STATUS_PROCESSED};
use crate::models::{Deadline, Publication, PublicationDeadline, User, record_activity};
use crate::services::publications::import::SUBJECT_TYPE;

/// Sends the publications of a cancelled deadline back to the inbox when no other deadline came from them: a wrong
/// deadline is gone, the act it answered is not. Call it in the transaction that cancels.
pub async fn reopen_for_cancelled(deadline: &Deadline, actor: &User) -> laravel::Result<()> {
    let linked = PublicationDeadline::query()
        .filter(PublicationDeadline::firm_id.eq(deadline.firm_id) & PublicationDeadline::deadline_id.eq(deadline.id))
        .select_column(PublicationDeadline::publication_id);
    let publications = Publication::query()
        .filter(
            Publication::firm_id.eq(deadline.firm_id)
                & Publication::id.is_in(linked)
                & Publication::status.eq(STATUS_PROCESSED),
        )
        .get()
        .await?;
    for mut publication in publications {
        if publication.is_cancelled() || has_live_deadline(&publication).await? {
            continue;
        }
        update!(publication { status: STATUS_MATCHED }).await?;
        record_activity(
            Some(deadline.firm_id),
            Some(actor.id),
            "publication.reopened",
            Some(SUBJECT_TYPE),
            Some(publication.id),
            json!({ "deadline_id": deadline.id }),
        )
        .await?;
    }
    Ok(())
}

async fn has_live_deadline(publication: &Publication) -> laravel::Result<bool> {
    let linked = PublicationDeadline::query()
        .filter(
            PublicationDeadline::firm_id.eq(publication.firm_id)
                & PublicationDeadline::publication_id.eq(publication.id),
        )
        .select_column(PublicationDeadline::deadline_id);
    let mut live = Deadline::query().filter(
        Deadline::firm_id.eq(publication.firm_id) & Deadline::id.is_in(linked) & Deadline::cancelled_at.is_null(),
    );
    // A deadline left on a former case does not answer the act on this one (#519).
    if let Some(case_id) = publication.legal_case_id {
        live = live.filter(Deadline::legal_case_id.eq(case_id));
    }
    live.exists().await
}
