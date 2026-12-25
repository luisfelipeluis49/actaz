//! What happens to the deadlines of a publication that goes to another case (#519, `docs/domain/publications.md`).
//! They stay, with their dates: only a person decides about a deadline. Each one that stays behind is marked, its
//! responsible person is told, and the mark goes when somebody confirms that it belongs there or the publication comes
//! back.

use laravel::db;
use laravel::model::create;
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::{Deadline, LegalCase, Publication, PublicationDeadline, User, record_activity};
use crate::services::notifications::events::notify_publication_moved;

/// An open deadline that a change of case would leave behind, as the person sees it before saving.
#[derive(Serialize)]
pub struct StayingDeadline {
    pub id: i64,
    pub legal_case_id: i64,
    pub title: String,
    pub fatal_deadline: Date,
    pub assignee_name: Option<String>,
    /// The client of its case sees it in the portal today.
    pub client_sees: bool,
}

fn linked_ids(publication: &Publication) -> laravel::db::Builder {
    PublicationDeadline::query()
        .filter(
            PublicationDeadline::firm_id.eq(publication.firm_id)
                & PublicationDeadline::publication_id.eq(publication.id),
        )
        .select_column(PublicationDeadline::deadline_id)
}

/// The deadlines made from the publication, locked by id until the transaction ends. Lock them before the publication:
/// cancelling a deadline takes the two in that order.
pub async fn lock_linked(publication: &Publication) -> laravel::Result<Vec<Deadline>> {
    Deadline::query()
        .filter(Deadline::firm_id.eq(publication.firm_id) & Deadline::id.is_in(linked_ids(publication)))
        .order_by(Deadline::id.asc())
        .lock_for_update()
        .get()
        .await
}

fn is_open(deadline: &Deadline) -> bool {
    deadline.completed_at.is_none() && deadline.cancelled_at.is_none()
}

/// The open deadlines of the publication on cases this user may see, the nearest fatal date first.
pub async fn open_of(user_id: i64, publication: &Publication) -> laravel::Result<Vec<StayingDeadline>> {
    let firm_id = publication.firm_id;
    let deadlines = Deadline::query()
        .filter(Deadline::open_visible_to(user_id, firm_id) & Deadline::id.is_in(linked_ids(publication)))
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .get()
        .await?;
    let mut staying = Vec::with_capacity(deadlines.len());
    for deadline in deadlines {
        staying.push(staying_deadline(deadline).await?);
    }
    Ok(staying)
}

async fn staying_deadline(deadline: Deadline) -> laravel::Result<StayingDeadline> {
    let assignee_name = match deadline.assignee_id {
        Some(id) => User::find(id).await?.map(|user| user.name),
        None => None,
    };
    Ok(StayingDeadline {
        client_sees: client_sees(&deadline).await?,
        assignee_name,
        id: deadline.id,
        legal_case_id: deadline.legal_case_id,
        title: deadline.title,
        fatal_deadline: deadline.fatal_deadline,
    })
}

async fn client_sees(deadline: &Deadline) -> laravel::Result<bool> {
    let released = Deadline::query()
        .filter(Deadline::released_to_portal(deadline.firm_id) & Deadline::id.eq(deadline.id))
        .exists()
        .await?;
    if !released {
        return Ok(false);
    }
    let legal_case = case_of(deadline).await?;
    Ok(legal_case.is_some_and(|case| case.contact_id.is_some() && case.is_released_to_client()))
}

async fn case_of(deadline: &Deadline) -> laravel::Result<Option<LegalCase>> {
    LegalCase::query()
        .filter(LegalCase::id.eq(deadline.legal_case_id) & LegalCase::firm_id.eq(deadline.firm_id))
        .first()
        .await
}

/// Writes the link of a deadline just made from the publication, under the publication's lock, and says whether the
/// publication had gone to another case since it was read (#519). The link is then marked, as a move marks it. Call it
/// in a transaction, and change only the locked row it returns.
pub async fn link_deadline(
    seen: &Publication,
    deadline: &Deadline,
    actor_id: Option<i64>,
) -> laravel::Result<(Publication, bool)> {
    let publication = Publication::query()
        .filter(Publication::id.eq(seen.id) & Publication::firm_id.eq(seen.firm_id))
        .lock_for_update()
        .first_or_fail()
        .await?;
    let moved = publication.legal_case_id != Some(deadline.legal_case_id);
    create!(PublicationDeadline {
        firm_id: publication.firm_id,
        publication_id: publication.id,
        deadline_id: deadline.id,
        created_by_id: actor_id,
        moved_at: moved.then(|| laravel::now().timestamp()),
    })
    .await?;
    Ok((publication, moved))
}

/// Refuses a move made on a page that did not show every deadline that stays behind. Deadlines of cases the user may
/// not see are not asked about.
pub async fn ensure_seen(
    user_id: i64,
    publication: &Publication,
    new_case_id: i64,
    seen: &[i64],
) -> laravel::Result<()> {
    let unseen = open_of(user_id, publication)
        .await?
        .iter()
        .any(|d| d.legal_case_id != new_case_id && !seen.contains(&d.id));
    if unseen {
        return Err(invalid(
            "legal_case_id",
            "Há prazos desta publicação que ficam no processo atual. Confira a lista e vincule de novo.",
        ));
    }
    Ok(())
}

/// Marks the links of deadlines that stay on another case than `new_case_id`, and takes the mark from those of that
/// case. Call it in the transaction that moves the publication. Returns the open deadlines left behind.
pub async fn follow_case(
    publication: &Publication,
    linked: Vec<Deadline>,
    new_case_id: i64,
) -> laravel::Result<Vec<Deadline>> {
    let (firm_id, id) = (publication.firm_id, publication.id);
    db::query!(
        "UPDATE publication_deadlines l
         SET moved_at = CASE WHEN d.legal_case_id = {new_case_id} THEN NULL ELSE NOW() END,
             move_checked_at = NULL, move_checked_by_id = NULL, updated_at = NOW()
         FROM deadlines d
         WHERE d.id = l.deadline_id AND d.firm_id = l.firm_id AND l.firm_id = {firm_id} AND l.publication_id = {id}"
    )
    .update()
    .await?;
    Ok(linked
        .into_iter()
        .filter(|d| is_open(d) && d.legal_case_id != new_case_id)
        .collect())
}

/// Tells the responsible person of each deadline left behind, once for this move, and logs it on the deadline. The
/// other case is in neither.
pub async fn tell_left_behind(publication_id: i64, left: &[Deadline], actor_id: Option<i64>) -> laravel::Result<()> {
    for deadline in left {
        let metadata = json!({ "publication_id": publication_id, "legal_case_id": deadline.legal_case_id });
        record_activity(
            Some(deadline.firm_id),
            actor_id,
            "deadline.publication_moved",
            Some("deadline"),
            Some(deadline.id),
            metadata,
        )
        .await?;
        if let Some(legal_case) = case_of(deadline).await? {
            // No actor (the listing job) leaves nobody out: no user has the id 0.
            notify_publication_moved(deadline, &legal_case, actor_id.unwrap_or(0)).await?;
        }
    }
    Ok(())
}

/// A person says the deadline belongs to its case: the warning goes and the release to the portal comes back.
pub async fn confirm_stays(deadline: &Deadline, actor: &User) -> laravel::Result<()> {
    let (firm_id, id) = (deadline.firm_id, deadline.id);
    db::transaction(async |_| {
        let locked = Deadline::locked(firm_id, id).await?;
        let checked = db::query!(
            "UPDATE publication_deadlines
             SET moved_at = NULL, move_checked_at = NOW(), move_checked_by_id = {actor.id}, updated_at = NOW()
             WHERE firm_id = {firm_id} AND deadline_id = {id} AND moved_at IS NOT NULL"
        )
        .update()
        .await?;
        if checked == 0 || locked.cancelled_at.is_some() {
            return Err(invalid("workflow", "Não há conferência pendente neste prazo."));
        }
        record_activity(
            Some(firm_id),
            Some(actor.id),
            "deadline.moved_publication_checked",
            Some("deadline"),
            Some(id),
            json!({ "legal_case_id": locked.legal_case_id }),
        )
        .await?;
        Ok(())
    })
    .await
}
