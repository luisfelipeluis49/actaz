//! Several contacts with one e-mail address, and an address that changes (#519, ADR 0096).

use app::mail::OutboxPlainMail;
use app::models::{Contact, DocumentRequirement, Firm, User};
use app::services::portal;
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{
    deliver_outbox, extract_magic_token_from_body, extract_otp_from_body, invite_contact, login_mail_bodies,
    login_portal, release_case, request_document, setup_fixture,
};

const EMAIL: &str = "ana@cliente.com.br";

async fn namesake(firm: &Firm) -> laravel::Result<Contact> {
    create!(Contact::factory() { firm_id: firm.id, name: "Empresa da Ana", email: Some(EMAIL.to_string()) }).await
}

#[laravel::test]
async fn a_contact_without_access_does_not_lock_the_client_out(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, ana, _) = setup_fixture().await?;
    let mail = mail::fake();
    // Ana's own contact is the older one and has no access; the login opens the other.
    let company = namesake(&firm).await?;
    invite_contact(&app, &admin, &company).await;
    let login = login_portal(&app, &mail, EMAIL).await;
    login.assert_redirect_to("/portal");
    app.assert_database_has("portal_sessions", json!({ "contact_id": company.id }))
        .await;
    app.assert_database_missing("portal_sessions", json!({ "contact_id": ana.id }))
        .await;
    Ok(())
}

#[laravel::test]
async fn an_address_with_two_accesses_opens_none(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, ana, _) = setup_fixture().await?;
    let mail = mail::fake();
    invite_contact(&app, &admin, &ana).await;
    let company = namesake(&firm).await?;
    app.post(format!("/erp/crm/contacts/{}/portal/convite", company.id))
        .acting_as(&admin)
        .await
        .assert_invalid(&["portal"]);

    // Two accesses from before this rule. The answer is the one for an unknown address.
    let invitation = portal::Invitation {
        actor_user_id: admin.id,
        ip: None,
        user_agent: None,
        portal_origin: "https://actaz.test",
    };
    portal::invite_contact(&firm, &company, EMAIL, invitation).await?;
    app.post("/portal/entrar")
        .form([("email", EMAIL)])
        .await
        .assert_redirect_to("/portal/codigo");
    deliver_outbox().await?;
    assert!(login_mail_bodies(&mail).is_empty());
    for contact in [&ana, &company] {
        app.assert_database_has(
            "portal_audit_logs",
            json!({ "contact_id": contact.id, "action": "portal.login.shared_email" }),
        )
        .await;
    }
    Ok(())
}

/// Corrects the e-mail in the form "Editar".
async fn change_address(app: &Application, admin: &User, contact: &Contact) -> laravel::Result<()> {
    let revision = app::services::client_registration::revision(contact.firm_id, contact.id).await?;
    app.put(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(admin)
        .json(json!({
            "kind": "person", "name": contact.name, "email": "ana.nova@cliente.com.br", "revision": revision,
        }))
        .await
        .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn nothing_waiting_leaves_for_the_old_address(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let (_, admin, _, _, _, ana, legal_case) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    invite_contact(&app, &admin, &ana).await;
    release_case(&app, &admin, legal_case.id, true).await.assert_redirect();
    let request = Box::pin(request_document(&app, &admin, &legal_case)).await?;
    app.post("/portal/entrar").form([("email", EMAIL)]).await;

    change_address(&app, &admin, &ana).await?;
    deliver_outbox().await?;
    assert!(
        mail.sent::<OutboxPlainMail>().is_empty(),
        "invitation, request and login"
    );
    let request = DocumentRequirement::find_or_fail(request).await?;
    assert!(request.portal_notified_at.is_none(), "the client has not heard of it");

    // The new address gets its invitation at once, and with it the news about the document.
    invite_contact(&app, &admin, &ana).await;
    deliver_outbox().await?;
    assert_eq!(mail.sent::<OutboxPlainMail>().len(), 1);
    let request = DocumentRequirement::find_or_fail(request.id).await?;
    assert!(request.portal_notified_at.is_some());
    Ok(())
}

#[laravel::test]
async fn a_new_address_ends_the_sessions_of_the_old_one(app: Application) -> laravel::Result<()> {
    let (_, admin, _, _, _, ana, _) = setup_fixture().await?;
    let mail = mail::fake();
    invite_contact(&app, &admin, &ana).await;
    let login = login_portal(&app, &mail, EMAIL).await;
    app.get("/portal").with_cookies_from(&login).await.assert_ok();

    change_address(&app, &admin, &ana).await?;
    app.get("/portal")
        .with_cookies_from(&login)
        .await
        .assert_redirect_to("/portal/entrar");
    Ok(())
}

/// A login that was stored just after the address changed: the change could not end it, so the login itself is refused.
#[laravel::test]
async fn a_login_asked_for_with_the_old_address_opens_nothing(app: Application) -> laravel::Result<()> {
    let (_, admin, _, _, _, ana, _) = setup_fixture().await?;
    let mail = mail::fake();
    invite_contact(&app, &admin, &ana).await;
    app.post("/portal/entrar").form([("email", EMAIL)]).await;
    deliver_outbox().await?;
    let body = login_mail_bodies(&mail).pop().expect("login mail");
    db::query!("UPDATE contacts SET email = 'ana.nova@cliente.com.br' WHERE id = {ana.id}")
        .update()
        .await?;

    let code = extract_otp_from_body(&body);
    app.post("/portal/codigo")
        .form([("email", EMAIL), ("code", code.as_str())])
        .await;
    let token = extract_magic_token_from_body(&body);
    app.post("/portal/magic").form([("token", token.as_str())]).await;
    app.assert_database_missing("portal_sessions", json!({ "contact_id": ana.id }))
        .await;

    // The same link works for the address it was sent to.
    db::query!("UPDATE contacts SET email = {EMAIL} WHERE id = {ana.id}")
        .update()
        .await?;
    app.post("/portal/magic")
        .form([("token", token.as_str())])
        .await
        .assert_redirect_to("/portal");
    Ok(())
}
