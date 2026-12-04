//! Follow-ups (#36, ADR 0024) stop in the transaction of the change that ends them: a reply from the lead, a loss
//! (rule 7: no reminders for a lost lead) or a win. `at_dispatch` runs these listeners inside that transaction, so
//! the cancellation commits or rolls back with it. The hourly sweep checks the same facts again.

use laravel::event::{Event, listener};

use crate::events::{ContactInteractionLogged, OpportunityLost, OpportunityWon};
use crate::models::follow_up::{CANCEL_LOST, CANCEL_REPLIED, CANCEL_WON};
use crate::services::follow_ups::{self, Scope};

/// A new inbound entry is the lead's reply (ADR 0022). Corrections restate an old entry and are not a reply.
#[listener(at_dispatch)]
pub async fn cancel_follow_ups_on_reply(event: Event<ContactInteractionLogged>) -> laravel::Result<()> {
    if event.direction == "entrada" && event.corrects_interaction_id.is_none() {
        follow_ups::cancel_open(
            event.firm_id,
            Scope::Contact(event.contact_id),
            CANCEL_REPLIED,
            Some(event.actor_user_id),
        )
        .await?;
    }
    Ok(())
}

#[listener(at_dispatch)]
pub async fn cancel_follow_ups_on_loss(event: Event<OpportunityLost>) -> laravel::Result<()> {
    follow_ups::cancel_open(
        event.firm_id,
        Scope::Opportunity(event.opportunity_id),
        CANCEL_LOST,
        None,
    )
    .await?;
    Ok(())
}

#[listener(at_dispatch)]
pub async fn cancel_follow_ups_on_win(event: Event<OpportunityWon>) -> laravel::Result<()> {
    follow_ups::cancel_open(
        event.firm_id,
        Scope::Opportunity(event.opportunity_id),
        CANCEL_WON,
        None,
    )
    .await?;
    Ok(())
}
