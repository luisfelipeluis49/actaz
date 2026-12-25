//! "Convidar" and "Reenviar convite" send an e-mail, and staff see what became of it (#519).

use app::mail::OutboxPlainMail;
use app::models::{Contact, PortalAccess, User};
use app::services::mail_outbox::CATEGORY_PORTAL_INVITATION;
use laravel::db;
use laravel::mail;
use laravel::model::update;
use laravel::queue;
use laravel::testing::prelude::*;

use super::{deliver_outbox, invite_contact, setup_fixture};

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

    invite_contact(&app, &admin, &contact).await;
    deliver_outbox().await?;
    assert_eq!(mail.sent::<OutboxPlainMail>().len(), 2, "Reenviar convite");
    Ok(())
}

#[laravel::test]
async fn a_contact_without_an_address_is_not_invited(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, mut contact, _) = setup_fixture().await?;
    update!(contact { email: None::<String> }).await?;
    app.post(format!("/erp/crm/contacts/{}/portal/convite", contact.id))
        .acting_as(&admin)
        .await
        .assert_invalid(&["portal"]);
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
