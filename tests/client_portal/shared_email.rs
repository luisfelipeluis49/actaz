//! Several contacts with one e-mail address, and an address that changes (#519, ADR 0096).

use app::mail::OutboxPlainMail;
use app::models::{Contact, Firm};
use app::services::portal;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{deliver_outbox, invite_contact, login_portal, setup_fixture};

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
    portal::invite_contact(&firm, &company, admin.id, None, None).await?;
    app.post("/portal/entrar")
        .form([("email", EMAIL)])
        .await
        .assert_redirect_to("/portal/codigo");
    deliver_outbox().await?;
    assert!(mail.sent::<OutboxPlainMail>().is_empty());
    for contact in [&ana, &company] {
        app.assert_database_has(
            "portal_audit_logs",
            json!({ "contact_id": contact.id, "action": "portal.login.shared_email" }),
        )
        .await;
    }
    Ok(())
}

#[laravel::test]
async fn a_new_address_ends_the_sessions_of_the_old_one(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, ana, _) = setup_fixture().await?;
    let mail = mail::fake();
    invite_contact(&app, &admin, &ana).await;
    let login = login_portal(&app, &mail, EMAIL).await;
    app.get("/portal").with_cookies_from(&login).await.assert_ok();

    let revision = app::services::client_registration::revision(firm.id, ana.id).await?;
    app.put(format!("/erp/crm/contacts/{}", ana.id))
        .acting_as(&admin)
        .json(json!({
            "kind": "person", "name": ana.name, "email": "ana.nova@cliente.com.br", "revision": revision,
        }))
        .await
        .assert_redirect();
    app.get("/portal")
        .with_cookies_from(&login)
        .await
        .assert_redirect_to("/portal/entrar");
    Ok(())
}
