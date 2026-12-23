// Follow-ups (#36)
pub mod follow_ups;

use laravel::event::{Event, listener};
use laravel::model::{Created, Updated};

use crate::events::{
    ContactCreated, ContactInteractionLogged, DocumentValidationRequested, UserLoggedIn, UserProfileUpdated,
};
use crate::jobs::{IndexRagSource, ValidateDocumentRequirement};
use crate::models::deadline_review::CalendarProposalMade;
use crate::models::legal_case::{CaseSealingChanged, UnsealedCaseSaved};
use crate::models::rag_chunk::SOURCE_LEGAL_CASE;
use crate::models::{Contact, record_activity};
use crate::services::case_sealing;
use crate::services::notifications::events::notify_calendar_proposal;

#[listener]
pub async fn log_user_logged_in(event: Event<UserLoggedIn>) -> laravel::Result<()> {
    record_activity(
        event.firm_id,
        Some(event.user_id),
        "auth.login",
        Some("User"),
        Some(event.user_id),
        serde_json::json!({ "user_id": event.user_id }),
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
        event.actor_user_id,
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

#[listener(at_dispatch)]
pub async fn sync_contact_match_keys_on_create(event: Event<Created<Contact>>) -> laravel::Result<()> {
    crate::services::contact_match_keys::recompute_for_contact_db(event.model.firm_id, event.model.id).await
}

#[listener(at_dispatch)]
pub async fn sync_contact_match_keys_on_update(event: Event<Updated<Contact>>) -> laravel::Result<()> {
    if event.changes.has(Contact::email)
        || event.changes.has(Contact::phone)
        || event.changes.has(Contact::anonymized_at)
    {
        crate::services::contact_match_keys::recompute_for_contact_db(event.model.firm_id, event.model.id).await?;
    }
    Ok(())
}

/// The deadline's lawyer hears of a proposal in the transaction that stores it.
#[listener(at_dispatch)]
pub async fn notify_of_calendar_proposal(event: Event<CalendarProposalMade>) -> laravel::Result<()> {
    notify_calendar_proposal(&event.deadline, &event.review).await?;
    Ok(())
}

/// Runs inside the transaction that writes the case, so a case is never sealed while something of it stays readable.
#[listener(at_dispatch)]
pub async fn follow_case_sealing(event: Event<CaseSealingChanged>) -> laravel::Result<()> {
    case_sealing::follow(event.firm_id, event.legal_case_id, event.sealed).await
}

#[listener(at_dispatch)]
pub async fn index_unsealed_case(event: Event<UnsealedCaseSaved>) -> laravel::Result<()> {
    laravel::queue::dispatch(IndexRagSource {
        firm_id: event.firm_id,
        source_type: SOURCE_LEGAL_CASE.to_string(),
        source_id: event.legal_case_id,
    })
    .await?;
    Ok(())
}

#[listener(at_dispatch)]
pub async fn queue_document_validation(event: Event<DocumentValidationRequested>) -> laravel::Result<()> {
    laravel::queue::dispatch(ValidateDocumentRequirement {
        firm_id: event.firm_id,
        user_id: event.user_id,
        requirement_id: event.requirement_id,
        vault_document_id: event.vault_document_id,
    })
    .await?;
    Ok(())
}
