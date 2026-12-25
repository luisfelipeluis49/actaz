//! The deadlines made from a publication, as its page lists them.

use laravel::time::civil;
use serde::Serialize;

use crate::models::publication_review::visible_deadline_ids;
use crate::models::{Deadline, Publication, PublicationDeadline};

#[derive(Serialize)]
pub(super) struct LinkedDeadline {
    id: i64,
    title: String,
    fatal_deadline: civil::Date,
    completed: bool,
    cancelled: bool,
    /// It stayed on a former case of the publication (#519).
    on_another_case: bool,
}

/// Only those of cases this user may see: the publication may have left a sealed case, and its deadlines stayed there.
pub(super) async fn linked_deadlines(user_id: i64, publication: &Publication) -> laravel::Result<Vec<LinkedDeadline>> {
    let linked = PublicationDeadline::query()
        .filter(
            PublicationDeadline::firm_id.eq(publication.firm_id)
                & PublicationDeadline::publication_id.eq(publication.id),
        )
        .select_column(PublicationDeadline::deadline_id);
    Ok(Deadline::query()
        .filter(
            Deadline::firm_id.eq(publication.firm_id)
                & Deadline::id.is_in(linked)
                & Deadline::id.is_in(visible_deadline_ids(user_id, publication.firm_id)),
        )
        .order_by(Deadline::fatal_deadline.asc())
        .get()
        .await?
        .into_iter()
        .map(|d| LinkedDeadline {
            on_another_case: publication.legal_case_id != Some(d.legal_case_id),
            id: d.id,
            title: d.title,
            fatal_deadline: d.fatal_deadline,
            completed: d.completed_at.is_some(),
            cancelled: d.cancelled_at.is_some(),
        })
        .collect())
}
