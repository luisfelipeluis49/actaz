//! Conversations whose contact is gone by the time they are stored (#393, ADR 0083).

use super::interruption::Meanwhile;
use super::seed::{about, count_runs, record_statements, seed_client_with_case, seed_contact, seed_run, seed_session};
use super::{app_with_gemini, setup_firm_and_admin};
use app::models::{AgentRun, AgentSession, Contact, User};
use app::services::agent_routing::UserRoutingMode;
use app::services::agent_run_creation::{CreatedRun, NewRequest, NewSession, continue_session, start_session};
use app::services::crm_retention;
use app::services::lgpd_requests::create_portal_request;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::validation::InvalidInput;

const NAME: &str = "Otávio Sigiloso Reis";

fn request() -> NewRequest<'static> {
    NewRequest {
        prompt: "Prepare o retorno".to_string(),
        routing_mode: UserRoutingMode::Automatico,
        workflow: None,
        files: &[],
    }
}

/// Stores a new conversation about the contact, as the handler does after its checks.
async fn start_about(user: &User, contact: &Contact) -> laravel::Result<CreatedRun> {
    let new = NewSession {
        firm_id: contact.firm_id,
        user_id: user.id,
        legal_case_id: None,
        contact_id: Some(contact.id),
    };
    start_session(new, request()).await
}

fn assert_contact_gone(created: laravel::Result<CreatedRun>) {
    let refused = created.expect_err("the contact is gone");
    assert_eq!(refused.status(), 422, "{refused:?}");
    let invalid = refused.downcast_ref::<InvalidInput>().expect("a field error");
    assert_eq!(
        invalid.errors()["contact_id"],
        ["Este contato não está mais disponível."]
    );
}

#[laravel::test(app = app_with_gemini)]
async fn a_contact_erased_after_the_check_gets_no_conversation(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    // A former client keeps a row without data, a lead leaves none.
    let client = create!(Contact::factory() {
        firm_id: firm.id,
        anonymized_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let lead = seed_contact(firm.id, NAME).await?;
    assert!(Box::pin(crm_retention::request_erasure(firm.id, lead.id, admin.id)).await?);

    for gone in [&client, &lead] {
        assert_contact_gone(start_about(&admin, gone).await);
    }
    assert_eq!(count_runs().await?, (0, 0));
    Ok(())
}

/// A partial anonymization keeps the client and only cuts the link of the conversation.
#[laravel::test(app = app_with_gemini)]
async fn a_conversation_that_lost_its_contact_does_not_go_on_about_them(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let client = seed_client_with_case(firm.id, NAME).await?;
    let mut session = seed_session(firm.id, admin.id, about(client.id)).await?;
    let run = seed_run(&session, "completed").await?;
    let erasure = create_portal_request(firm.id, client.id, "eliminacao").await?;
    let anonymized = Meanwhile::ClientIsAnonymized {
        request_id: erasure.id,
        revision: erasure.revision,
    };
    anonymized.happen(&run).await?;

    assert_eq!(session.contact_id, Some(client.id), "loaded before the anonymization");
    assert_contact_gone(continue_session(&mut session, request()).await);
    assert_eq!(count_runs().await?, (1, 1));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_conversation_goes_on_about_the_contact_a_merge_kept(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let source = seed_contact(firm.id, NAME).await?;
    let target = create!(Contact::factory() { firm_id: firm.id }).await?;
    let mut session = seed_session(firm.id, admin.id, about(source.id)).await?;
    let run = seed_run(&session, "completed").await?;
    Meanwhile::ContactIsMergedInto(target.id).happen(&run).await?;

    assert_contact_gone(continue_session(&mut session, request()).await);
    assert_eq!(count_runs().await?, (1, 1));
    let mut session = AgentSession::find_or_fail(session.id).await?;
    let created = continue_session(&mut session, request()).await?;
    let run = AgentRun::find_or_fail(created.run_id).await?;
    assert_eq!((run.contact_id, run.status.as_str()), (Some(target.id), "queued"));
    Ok(())
}

/// The tests above let the erasure come first. These locks cover the other order: they make an erasure that comes
/// during the insert wait, and then find the new rows. The firm comes before the contact, as in an erasure.
#[laravel::test(app = app_with_gemini)]
async fn the_contact_is_held_before_anything_is_stored(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let contact = seed_contact(firm.id, NAME).await?;
    let statements = record_statements();
    let created = start_about(&admin, &contact).await?;
    let mut session = AgentSession::find_or_fail(created.session_id).await?;
    continue_session(&mut session, request()).await?;

    let statements = statements.lock().unwrap();
    let relevant = statements
        .iter()
        .filter(|sql| sql.contains("for key share") || sql.contains("for share") || sql.starts_with("insert"));
    let steps: Vec<&str> = relevant
        .map(|sql| match sql {
            sql if sql.contains("from firms") => "firm",
            sql if sql.contains("from contacts") => "contact",
            _ => "insert",
        })
        .collect();
    let (start, follow_up) = (
        ["firm", "contact", "insert", "insert", "insert"],
        ["firm", "contact", "insert", "insert"],
    );
    assert_eq!(steps, [&start[..], &follow_up[..]].concat());
    Ok(())
}
