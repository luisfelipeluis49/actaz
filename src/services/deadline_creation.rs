//! A new deadline with its responsible person, whatever page it comes from: "Novo prazo", a publication, a hearing or an
//! expert examination (#519). The person is checked, and put on the case's team when asked, in the same transaction.

use laravel::db;

use crate::models::deadline::{NewDeadline, calculate_or_invalid, create_deadline_for_case};
use crate::models::deadline_workflow::invalid;
use crate::models::{Deadline, LegalCase, User};
use crate::services::deadline_assignees::{self, Choice};
use crate::services::notifications::events::notify_deadline_assigned;
use crate::services::webhooks_outbound::{EVENT_DEADLINE_CREATED, enqueue_event};
use crate::support::deadlines::{DeadlineKind, DeadlineRequest, RECESS_UNANSWERED};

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

/// Refuses a criminal deadline that meets 20/12–20/01 while nobody said whether an exception of CPP Art. 798-A applies
/// (#519). Only for the forms a person fills in: elsewhere the earlier date stands, with a warning.
pub async fn recess_answered(firm_id: i64, request: &DeadlineRequest) -> laravel::Result<()> {
    if request.kind != DeadlineKind::Criminal || request.recess.is_some() {
        return Ok(());
    }
    let calculation = Box::pin(calculate_or_invalid(firm_id, request)).await?;
    if calculation.has_warning(RECESS_UNANSWERED) {
        return Err(invalid(
            "recess_rule",
            "O prazo passa por 20/12 a 20/01. Diga se alguma exceção do Art. 798-A do CPP se aplica.",
        ));
    }
    Ok(())
}
