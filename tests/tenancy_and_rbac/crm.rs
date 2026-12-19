use super::seed_two_firms_and_users;
use app::models::{Contact, Firm, FirmUser, Profile, User};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn crm_lists_only_matching_contacts_from_the_active_firm(app: Application) -> laravel::Result<()> {
    let (firm, other_firm, admin, _) = seed_two_firms_and_users().await?;
    let contact = create!(Contact::factory() { firm_id: firm.id, name: "Contato de triagem" }).await?;
    create!(Contact::factory() { firm_id: other_firm.id, name: "Contato de triagem externo" }).await?;
    create!(Contact::factory() { firm_id: firm.id, name: "Outro contato" }).await?;
    let viewer_without_permissions = User::factory().create().await?;
    let profile = Profile::factory().create().await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: viewer_without_permissions.id,
        profile_id: profile.id,
        active: true
    })
    .await?;

    assert_without_permissions_is_forbidden(&app, &viewer_without_permissions, &contact).await;

    // The list projection can still read contact metadata when triage ciphertext cannot be opened.
    laravel::db::query!("UPDATE contacts SET subject = 'unreadable' WHERE firm_id = {firm.id} AND id = {contact.id}")
        .update()
        .await?;

    let response = app
        .get("/erp/crm/contacts?q=triagem&type=lead&status=new&source=manual")
        .acting_as(&admin)
        .await;
    response
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/Contacts")
        .equals("contacts.total", 1)
        .equals("contacts.data.0.id", contact.id);

    Ok(())
}

async fn assert_without_permissions_is_forbidden(app: &Application, viewer: &User, contact: &Contact) {
    app.get("/erp/crm/contacts").acting_as(viewer).await.assert_forbidden();
    app.get(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(viewer)
        .await
        .assert_forbidden();
}

async fn assert_collaborator_registers_basic_contact(app: &Application, firm: &Firm, collaborator: &User) {
    // EOAB arts. 1º II and 3º §2º: collaborators only register basic contact details.
    app.get("/erp/crm/triagem")
        .acting_as(collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/Triage")
        .equals("legal_triage", false);
    app.post("/erp/crm/contacts")
        .acting_as(collaborator)
        .form([
            ("name", "Ana"),
            ("email", "ana@example.com"),
            ("subject", "Assunto restrito"),
            ("description", "Descrição restrita"),
            ("service_sensitive_data", "1"),
        ])
        .await
        .assert_redirect();

    app.assert_database_has(
        "contacts",
        json!({
            "firm_id": firm.id, "name": "Ana", "subject": null, "description": null, "legal_basis": "lgpd_7_v",
        }),
    )
    .await;
    app.assert_database_missing("contact_consents", json!({ "firm_id": firm.id }))
        .await;
}

#[laravel::test]
async fn legal_triage_fields_are_restricted_to_lawyer_profiles(app: Application) -> laravel::Result<()> {
    let (firm, _, _, _) = seed_two_firms_and_users().await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();
    let supervised = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();

    assert_collaborator_registers_basic_contact(&app, &firm, &collaborator).await;

    app.get("/erp/crm/triagem")
        .acting_as(&supervised)
        .await
        .assert_forbidden();
    app.post("/erp/crm/contacts")
        .acting_as(&supervised)
        .form([("name", "Ana")])
        .await
        .assert_forbidden();
    Ok(())
}
