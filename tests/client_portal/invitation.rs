//! "Convidar" and "Reenviar convite" send an e-mail, and staff see what became of it (#519).

use app::mail::OutboxPlainMail;
use app::models::{Contact, DocumentRequirement, PortalAccess, User};
use app::services::mail_outbox::CATEGORY_PORTAL_INVITATION;
use laravel::db;
use laravel::mail::{self, MailFake};
use laravel::model::update;
use laravel::queue;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::release::request_mails;
use super::{deliver_outbox, invite_contact, release_case, request_document, setup_fixture};

async fn invitation_mail_on_the_page(app: &Application, admin: &User, contact: &Contact) -> Option<String> {
    let page = app
        .get(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(admin)
        .await;
    page.assert_ok();
    let page = page.assert_inertia();
    page.prop("portal_invitation_mail")
        .and_then(|state| state.as_str())
        .map(str::to_owned)
}

async fn invite(app: &Application, admin: &User, contact: &Contact) -> TestResponse {
    app.post(format!("/erp/crm/contacts/{}/portal/convite", contact.id))
        .acting_as(admin)
        .await
}

async fn suspend(app: &Application, admin: &User, contact: &Contact) {
    app.post(format!("/erp/crm/contacts/{}/portal/suspender", contact.id))
        .acting_as(admin)
        .await
        .assert_redirect();
}

/// The bodies of the invitations that left, oldest first.
fn invitations(mail: &MailFake) -> Vec<String> {
    mail.sent::<OutboxPlainMail>()
        .iter()
        .map(|sent| sent.mailable())
        .filter(|mail| mail.subject.starts_with("Convite"))
        .map(|mail| mail.body.clone())
        .collect()
}

#[laravel::test]
async fn an_invitation_is_an_email_with_the_address_and_without_a_token(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, contact, legal_case) = setup_fixture().await?;
    let mail = mail::fake();
    let _queue = queue::fake();
    invite_contact(&app, &admin, &contact).await;
    assert_eq!(
        invitation_mail_on_the_page(&app, &admin, &contact).await.as_deref(),
        Some("pending")
    );
    deliver_outbox().await?;
    assert_eq!(
        invitation_mail_on_the_page(&app, &admin, &contact).await.as_deref(),
        Some("sent")
    );

    let sent = mail.sent::<OutboxPlainMail>();
    assert_eq!(sent.len(), 1);
    let invitation = sent[0].mailable();
    assert!(invitation.subject.contains(&firm.name));
    assert!(invitation.body.contains(&firm.name));
    assert!(invitation.body.contains("/portal/entrar"), "{}", invitation.body);
    assert!(!invitation.body.contains("token="));
    assert!(!invitation.body.contains(&legal_case.title));

    invite(&app, &admin, &contact).await.assert_invalid(&["portal"]);
    app.travel(11.minutes());
    invite_contact(&app, &admin, &contact).await;
    deliver_outbox().await?;
    assert_eq!(invitations(&mail).len(), 2, "Reenviar convite");
    Ok(())
}

#[laravel::test]
async fn a_contact_without_an_address_is_not_invited(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, mut contact, _) = setup_fixture().await?;
    update!(contact { email: None::<String> }).await?;
    invite(&app, &admin, &contact).await.assert_invalid(&["portal"]);
    assert!(PortalAccess::find_for_contact(firm.id, contact.id).await?.is_none());
    app.assert_database_missing("mail_outbox", json!({ "category": CATEGORY_PORTAL_INVITATION }))
        .await;
    Ok(())
}

#[laravel::test]
async fn staff_see_that_the_invitation_did_not_arrive(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, contact, _) = setup_fixture().await?;
    let _mail = mail::fake();
    let _queue = queue::fake();
    invite_contact(&app, &admin, &contact).await;
    db::query!(
        "UPDATE mail_outbox SET status = 'failed'
         WHERE firm_id = {firm.id} AND category = {CATEGORY_PORTAL_INVITATION}"
    )
    .update()
    .await?;
    assert_eq!(
        invitation_mail_on_the_page(&app, &admin, &contact).await.as_deref(),
        Some("failed")
    );
    invite_contact(&app, &admin, &contact).await;
    assert_eq!(
        invitation_mail_on_the_page(&app, &admin, &contact).await.as_deref(),
        Some("pending"),
        "the state is that of the last invitation"
    );
    Ok(())
}

#[laravel::test]
async fn a_corrected_address_gets_its_invitation_at_once_and_the_old_one_is_stopped(
    app: Application,
) -> laravel::Result<()> {
    let (_, admin, _, _, _, mut contact, _) = setup_fixture().await?;
    let mail = mail::fake();
    let _queue = queue::fake();
    invite_contact(&app, &admin, &contact).await;
    update!(contact {
        email: Some("ana.certa@cliente.com.br".to_owned())
    })
    .await?;
    invite_contact(&app, &admin, &contact).await;
    deliver_outbox().await?;
    assert_eq!(invitations(&mail).len(), 1);
    mail.assert_sent_to::<OutboxPlainMail>("ana.certa@cliente.com.br");
    Ok(())
}

#[laravel::test]
async fn no_invitation_leaves_after_a_suspension_and_the_way_back_stays_open(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, contact, _) = setup_fixture().await?;
    let mail = mail::fake();
    let _queue = queue::fake();
    invite_contact(&app, &admin, &contact).await;
    suspend(&app, &admin, &contact).await;
    deliver_outbox().await?;
    assert!(invitations(&mail).is_empty());
    assert_eq!(
        invitation_mail_on_the_page(&app, &admin, &contact).await.as_deref(),
        Some("cancelled")
    );

    // The first one never left, so this one does.
    invite_contact(&app, &admin, &contact).await;
    deliver_outbox().await?;
    assert_eq!(invitations(&mail).len(), 1);

    // This time the client has the invitation: the access comes back without another e-mail.
    suspend(&app, &admin, &contact).await;
    invite_contact(&app, &admin, &contact).await;
    deliver_outbox().await?;
    assert_eq!(invitations(&mail).len(), 1);
    let access = PortalAccess::find_for_contact(firm.id, contact.id)
        .await?
        .expect("access");
    assert!(access.is_login_allowed());
    Ok(())
}

#[laravel::test]
async fn the_invitation_announces_the_requests_made_before_it(app: Application) -> laravel::Result<()> {
    let (_, admin, _, _, _, contact, legal_case) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    let _queue = queue::fake();
    release_case(&app, &admin, legal_case.id, true).await.assert_redirect();
    let requests = [
        Box::pin(request_document(&app, &admin, &legal_case)).await?,
        Box::pin(request_document(&app, &admin, &legal_case)).await?,
    ];
    deliver_outbox().await?;
    assert!(mail.sent::<OutboxPlainMail>().is_empty(), "nobody to tell yet");

    invite_contact(&app, &admin, &contact).await;
    deliver_outbox().await?;
    let sent = invitations(&mail);
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("já pediu documentos"), "{}", sent[0]);
    assert!(!sent[0].contains("Comprovante") && !sent[0].contains(&legal_case.title));
    for id in requests {
        assert!(
            DocumentRequirement::find_or_fail(id)
                .await?
                .portal_notified_at
                .is_some()
        );
    }
    release_case(&app, &admin, legal_case.id, true).await.assert_redirect();
    deliver_outbox().await?;
    assert!(request_mails(&mail).is_empty(), "the invitation said it");
    Ok(())
}
