//! A new deadline with its responsible person, whatever page it comes from: "Novo prazo", a publication, a hearing or an
//! expert examination (#519). The person is checked, and put on the case's team when asked, in the same transaction.

use laravel::db;

use crate::models::deadline::{NewDeadline, create_deadline_for_case};
use crate::models::{Deadline, LegalCase, User};
use crate::services::deadline_assignees::{self, Choice};
use crate::services::notifications::events::notify_deadline_assigned;
use crate::services::webhooks_outbound::{EVENT_DEADLINE_CREATED, enqueue_event};

pub async fn create_assigned(
    legal_case: &LegalCase,
    actor: &User,
    new: NewDeadline,
    add_to_team: bool,
) -> laravel::Result<Deadline> {
    let choice = Choice {
        assignee_id: new.assignee_id,
        add_to_team,
    };
    let deadline = db::transaction(async |_| {
        deadline_assignees::settle(actor, legal_case, choice).await?;
        Box::pin(create_deadline_for_case(legal_case, actor, new)).await
    })
    .await?;
    enqueue_event(
        legal_case.firm_id,
        EVENT_DEADLINE_CREATED,
        "deadline",
        deadline.id,
        legal_case.is_sealed,
    )
    .await?;
    if let Some(assignee_id) = choice.assignee_id {
        notify_deadline_assigned(&deadline, legal_case, actor.id, assignee_id).await?;
    }
    Ok(deadline)
}
