//! The copy of somebody's data when one stored text cannot be read (#519): the copy is made, and it says so there.
use app::models::contact_interaction::ContactInteraction;
use app::models::{Contact, DataSubjectRequest, WhatsappMessage};
use app::services::lgpd_requests::{self, export};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;

use super::exports::seed_interaction_and_whatsapp;
use super::{find_zip_entry, setup_fixture};
use crate::common::encrypted::{NOT_READABLE, PLACEHOLDER, lose};

#[laravel::test]
async fn the_copy_names_what_it_could_not_read(_: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Carlos Export",
        subject: Some("Dúvida sobre contrato".to_string()),
    })
    .await?;
    seed_interaction_and_whatsapp(&f, &contact).await?;
    let talk = ContactInteraction::query().first_or_fail().await?;
    let message = WhatsappMessage::query().first_or_fail().await?;
    lose("contacts", "subject", contact.id).await?;
    lose("contact_interactions", "summary", talk.id).await?;
    lose("whatsapp_messages", "body_encrypted", message.id).await?;

    let req = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "portabilidade").await?;
    let _queue = queue::fake();
    let req = lgpd_requests::enqueue_export(f.firm_a.id, req.id, f.admin_a.id, req.revision).await?;
    Box::pin(export::process_export_job(f.firm_a.id, req.id)).await?;

    let req = DataSubjectRequest::find_or_fail(req.id).await?;
    assert_eq!(req.export_status.as_deref(), Some("ready"));
    let zip = lgpd_requests::download_export(f.firm_a.id, req.id, "staff", Some(f.admin_a.id)).await?;
    let json = find_zip_entry(&zip, "dados-titular.json").expect("dados-titular.json");
    assert_eq!(json.matches(NOT_READABLE).count(), 3, "{json}");
    assert!(json.contains("Carlos Export") && json.contains("5511988887777"));
    assert!(!json.contains(PLACEHOLDER));
    Ok(())
}
