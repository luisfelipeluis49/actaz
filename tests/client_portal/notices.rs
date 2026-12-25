//! How often a client hears of requested documents, and what stops an e-mail (#519).

use app::mail::OutboxPlainMail;
use app::models::{Contact, DocumentRequirement, LegalCase, User};
use app::services::crm_retention;
use laravel::db;
use laravel::mail::{self, MailFake};
use laravel::model::create;
use laravel::queue;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::release::request_mails;
use super::{deliver_outbox, invite_contact, release_case, request_document, setup_fixture};

struct Released {
    admin: User,
    contact: Contact,
    legal_case: LegalCase,
    mail: MailFake,
}

/// An invited client with a released case; the invitation has left.
async fn released_case(app: &Application) -> laravel::Result<Released> {
    let (_, admin, _, _, _, contact, legal_case) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    invite_contact(app, &admin, &contact).await;
    release_case(app, &admin, legal_case.id, true).await.assert_redirect();
    deliver_outbox().await?;
    Ok(Released {
        admin,
        contact,
        legal_case,
        mail,
    })
}

#[laravel::test]
async fn requests_made_in_a_row_cause_one_email_in_ten_minutes_and_none_is_lost(
    app: Application,
) -> laravel::Result<()> {
    let _queue = queue::fake();
    let at = Box::pin(released_case(&app)).await?;
    Box::pin(request_document(&app, &at.admin, &at.legal_case)).await?;
    deliver_outbox().await?;
    assert_eq!(request_mails(&at.mail).len(), 1);

    for _ in 0..3 {
        let id = Box::pin(request_document(&app, &at.admin, &at.legal_case)).await?;
        assert!(
            DocumentRequirement::find_or_fail(id)
                .await?
                .portal_notified_at
                .is_some()
        );
        deliver_outbox().await?;
    }
    assert_eq!(request_mails(&at.mail).len(), 1, "the next one waits");
    app.travel(11.minutes());
    deliver_outbox().await?;
    assert_eq!(request_mails(&at.mail).len(), 2, "one for the three");
    app.travel(11.minutes());
    deliver_outbox().await?;
    assert_eq!(request_mails(&at.mail).len(), 2);
    Ok(())
}

#[laravel::test]
async fn a_withdrawn_release_or_a_suspension_stops_the_notice_until_it_is_true_again(
    app: Application,
) -> laravel::Result<()> {
    let _queue = queue::fake();
    let at = Box::pin(released_case(&app)).await?;
    Box::pin(request_document(&app, &at.admin, &at.legal_case)).await?;
    let case_id = at.legal_case.id;
    release_case(&app, &at.admin, case_id, false).await.assert_redirect();
    deliver_outbox().await?;
    assert!(request_mails(&at.mail).is_empty());

    release_case(&app, &at.admin, case_id, true).await.assert_redirect();
    app.post(format!("/erp/crm/contacts/{}/portal/suspender", at.contact.id))
        .acting_as(&at.admin)
        .await
        .assert_redirect();
    deliver_outbox().await?;
    assert!(request_mails(&at.mail).is_empty());

    // The invitation left minutes ago, so the access comes back without one. The requests are announced again.
    invite_contact(&app, &at.admin, &at.contact).await;
    deliver_outbox().await?;
    assert_eq!(request_mails(&at.mail).len(), 1);
    Ok(())
}

#[laravel::test]
async fn revoking_the_access_stops_the_waiting_notice(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let at = Box::pin(released_case(&app)).await?;
    let requirement_id = Box::pin(request_document(&app, &at.admin, &at.legal_case)).await?;
    let announced = async || {
        DocumentRequirement::find_or_fail(requirement_id)
            .await
            .map(|requirement| requirement.portal_notified_at.is_some())
    };
    assert!(announced().await?, "its e-mail waits in the outbox");
    app.post(format!("/erp/crm/contacts/{}/portal/revogar", at.contact.id))
        .acting_as(&at.admin)
        .await
        .assert_redirect();
    assert!(!announced().await?);
    deliver_outbox().await?;
    assert!(request_mails(&at.mail).is_empty());
    Ok(())
}

/// The request is gone in both ways, so the e-mail about it must be too.
#[laravel::test]
async fn sealing_the_case_or_deleting_the_request_stops_the_notice(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let at = Box::pin(released_case(&app)).await?;
    let requirement_id = Box::pin(request_document(&app, &at.admin, &at.legal_case)).await?;
    app.delete(format!(
        "/erp/juridico/processos/{}/documentos-exigidos/{requirement_id}",
        at.legal_case.id
    ))
    .acting_as(&at.admin)
    .await
    .assert_redirect();
    deliver_outbox().await?;
    assert!(request_mails(&at.mail).is_empty(), "deleted");

    Box::pin(request_document(&app, &at.admin, &at.legal_case)).await?;
    app.put(format!("/erp/juridico/cases/{}", at.legal_case.id))
        .acting_as(&at.admin)
        .json(json!({
            "case_type": "judicial",
            "status": "active",
            "title": at.legal_case.title,
            "contact_id": at.contact.id,
            "is_sealed": true,
        }))
        .await
        .assert_redirect();
    deliver_outbox().await?;
    assert!(request_mails(&at.mail).is_empty(), "sealed");
    Ok(())
}

async fn save_request(app: &Application, at: &Released, requirement_id: i64, body: serde_json::Value) -> TestResponse {
    app.put(format!(
        "/erp/juridico/processos/{}/documentos-exigidos/{requirement_id}/portal",
        at.legal_case.id
    ))
    .acting_as(&at.admin)
    .json(body)
    .await
}

#[laravel::test]
async fn a_request_of_the_former_client_waits_for_nobody(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let at = Box::pin(released_case(&app)).await?;
    let firm_id = at.legal_case.firm_id;
    let requirement_id = Box::pin(request_document(&app, &at.admin, &at.legal_case)).await?;
    let next = create!(Contact::factory() { firm_id: firm_id, name: "Bruno Novo Cliente" }).await?;
    app.put(format!("/erp/juridico/cases/{}", at.legal_case.id))
        .acting_as(&at.admin)
        .json(json!({
            "case_type": "judicial",
            "status": "active",
            "title": at.legal_case.title,
            "contact_id": next.id,
        }))
        .await
        .assert_redirect();
    deliver_outbox().await?;
    assert!(
        request_mails(&at.mail).is_empty(),
        "the notice to the former client is stopped"
    );
    let requirement = DocumentRequirement::find_or_fail(requirement_id).await?;
    assert!(!requirement.portal_requested && requirement.portal_notified_at.is_none());

    release_case(&app, &at.admin, at.legal_case.id, true)
        .await
        .assert_redirect();
    save_request(&app, &at, requirement_id, json!({ "portal_requested": true }))
        .await
        .assert_invalid(&["portal_requested"]);
    db::query!("UPDATE document_requirements SET contact_id = {next.id} WHERE id = {requirement_id}")
        .update()
        .await?;
    save_request(&app, &at, requirement_id, json!({ "portal_requested": true }))
        .await
        .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn texts_for_the_client_have_a_limit(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let at = Box::pin(released_case(&app)).await?;
    let requirement_id = Box::pin(request_document(&app, &at.admin, &at.legal_case)).await?;
    let (allowed, too_long) = ("á".repeat(1_000), "á".repeat(1_001));
    let summary = async |text: &str| {
        app.put(format!("/erp/juridico/cases/{}/portal", at.legal_case.id))
            .acting_as(&at.admin)
            .json(json!({ "portal_enabled": true, "portal_status_summary": text }))
            .await
    };
    summary(&too_long).await.assert_invalid(&["portal_status_summary"]);
    summary(&allowed).await.assert_redirect();
    for field in ["portal_instruction", "portal_client_message"] {
        save_request(
            &app,
            &at,
            requirement_id,
            json!({ "portal_requested": true, field: too_long }),
        )
        .await
        .assert_invalid(&[field]);
    }
    Ok(())
}

#[laravel::test]
async fn erasure_deletes_every_email_to_the_client(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let at = Box::pin(released_case(&app)).await?;
    let lead = create!(Contact::factory() {
        firm_id: at.legal_case.firm_id,
        name: "Carla Interessada",
        email: Some("carla@cliente.com.br".to_string()),
    })
    .await?;
    invite_contact(&app, &at.admin, &lead).await;
    deliver_outbox().await?;
    app.travel(11.minutes());
    invite_contact(&app, &at.admin, &lead).await;
    app.post("/portal/entrar")
        .form([("email", "carla@cliente.com.br")])
        .await
        .assert_redirect();
    assert_eq!(mails_kept(lead.id).await?, 3, "two invitations and a sign-in code");

    let sent_before = at.mail.sent::<OutboxPlainMail>().len();
    assert!(Box::pin(crm_retention::request_erasure(lead.firm_id, lead.id, at.admin.id)).await?);
    assert_eq!(mails_kept(lead.id).await?, 0);
    assert_eq!(mails_kept(at.contact.id).await?, 1, "those of another client stay");
    deliver_outbox().await?;
    assert_eq!(at.mail.sent::<OutboxPlainMail>().len(), sent_before);
    Ok(())
}

async fn mails_kept(contact_id: i64) -> laravel::Result<i64> {
    let count = db::query!("SELECT count(*) FROM mail_outbox WHERE contact_id = {contact_id}")
        .scalar::<i64>()
        .await?;
    Ok(count.unwrap_or(0))
}
