//! The DJEN publication of the same act as a Domicílio communication, and the deadline it already has (#103 F3).

use laravel::model::create;

use crate::models::domicilio::DomicilioCommunication;
use crate::models::{Deadline, LegalCase, Publication, PublicationDeadline};

/// The DJEN publication of the same act: the one chosen by a lawyer, else the only active DJEN publication of the same
/// case made available on the sending date. Anything else stays unpaired (a separate deadline is safer than a
/// wrong pairing).
pub(super) async fn paired_publication(
    communication: &DomicilioCommunication,
    legal_case: &LegalCase,
) -> laravel::Result<Option<Publication>> {
    if let Some(id) = communication.djen_publication_id {
        return Publication::query()
            .filter(
                Publication::id.eq(id)
                    & Publication::firm_id.eq(communication.firm_id)
                    & Publication::legal_case_id.eq(legal_case.id),
            )
            .first()
            .await;
    }
    let candidates = Publication::query()
        .filter(
            Publication::firm_id.eq(communication.firm_id)
                & Publication::legal_case_id.eq(legal_case.id)
                & Publication::source.ne("stf_manual")
                & Publication::availability_date.eq(communication.sent_on)
                & Publication::cancelled_on.is_null()
                & Publication::source_active.eq(true),
        )
        .limit(2)
        .get()
        .await?;
    Ok(if candidates.len() == 1 {
        candidates.into_iter().next()
    } else {
        None
    })
}

/// The open deadline of the publication on its own case. One left on a former case is another matter: the act needs a
/// deadline where the publication is now (#519).
pub(super) async fn open_deadline_of(publication: &Publication) -> laravel::Result<Option<Deadline>> {
    let Some(case_id) = publication.legal_case_id else {
        return Ok(None);
    };
    let ids = PublicationDeadline::query()
        .filter(
            PublicationDeadline::firm_id.eq(publication.firm_id)
                & PublicationDeadline::publication_id.eq(publication.id),
        )
        .select_column(PublicationDeadline::deadline_id);
    Deadline::query()
        .filter(
            Deadline::id.is_in(ids)
                & Deadline::firm_id.eq(publication.firm_id)
                & Deadline::legal_case_id.eq(case_id)
                & Deadline::completed_at.is_null()
                & Deadline::cancelled_at.is_null(),
        )
        .order_by(Deadline::id.asc())
        .first()
        .await
}

pub(super) async fn link_publication(
    publication: &Publication,
    deadline_id: i64,
    actor_id: Option<i64>,
) -> laravel::Result<()> {
    create!(PublicationDeadline {
        firm_id: publication.firm_id,
        publication_id: publication.id,
        deadline_id: deadline_id,
        created_by_id: actor_id,
    })
    .await?;
    Ok(())
}
