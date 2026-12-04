// Follow-ups (#36)
pub mod follow_ups;

use laravel::event::{Event, listener};

use crate::events::{ContactCreated, ContactInteractionLogged, UserLoggedIn, UserProfileUpdated};
use crate::models::record_activity;

#[listener]
pub async fn log_user_logged_in(event: Event<UserLoggedIn>) -> laravel::Result<()> {
    record_activity(
        event.firm_id,
        Some(event.user_id),
        "auth.login",
        Some("User"),
        Some(event.user_id),
        serde_json::json!({ "email": event.email }),
    )
    .await?;

    Ok(())
}

#[listener]
pub async fn log_user_profile_updated(event: Event<UserProfileUpdated>) -> laravel::Result<()> {
    record_activity(
        Some(event.firm_id),
        Some(event.actor_user_id),
        "firm_user.profile_updated",
        Some("User"),
        Some(event.target_user_id),
        serde_json::json!({ "profile_id": event.profile_id }),
    )
    .await?;

    Ok(())
}

#[listener]
pub async fn log_contact_created(event: Event<ContactCreated>) -> laravel::Result<()> {
    record_activity(
        Some(event.firm_id),
        event.actor_user_id,
        "contact.created",
        Some("Contact"),
        Some(event.contact_id),
        serde_json::json!({ "source": event.source }),
    )
    .await?;

    Ok(())
}

#[listener(at_dispatch)]
pub async fn log_contact_interaction(event: Event<ContactInteractionLogged>) -> laravel::Result<()> {
    record_activity(
        Some(event.firm_id),
        Some(event.actor_user_id),
        "contact.interaction_logged",
        Some("ContactInteraction"),
        Some(event.interaction_id),
        serde_json::json!({
            "contact_id": event.contact_id,
            "direction": event.direction,
            "corrects_interaction_id": event.corrects_interaction_id,
        }),
    )
    .await?;
    Ok(())
}
