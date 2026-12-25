//! "Editar" for clients and leads.

use app::services::portal;
use laravel::mail;

use super::*;

#[laravel::test]
async fn an_edit_logs_the_names_of_the_fields_and_nothing_they_hold(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let marina = registered(&app, &admin, firm_id, person("Marina Teste", CPF)).await?;
    let before = log_of(&marina).await?;

    save(&app, &admin, &marina, person("Marina Teste", CPF))
        .await
        .assert_redirect();
    assert_eq!(log_of(&marina).await?, before, "nothing changed, so nothing is logged");

    let form = with(
        person("Marina Nova", OTHER_CPF),
        json!({ "address_street": "Rua dos Ipês" }),
    );
    save(&app, &admin, &marina, form).await.assert_redirect();
    let log = log_of(&marina).await?.replace(&before, "");
    assert!(
        log.contains(r#"contact.updated {"fields":["name","document","address"]}"#),
        "{log}"
    );
    for secret in ["11144477735", OTHER_CPF, "Nova", "Ipês"] {
        assert!(!log.contains(secret), "{log}");
    }
    assert_eq!(number_of(&marina).await?.as_deref(), Some("11144477735"));
    Ok(())
}

#[laravel::test]
async fn a_lead_that_is_a_company_gets_its_cnpj(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let lead = create!(Contact::factory() { firm_id: firm_id, name: "Padaria Teste" }).await?;
    app.get(format!("/erp/crm/contacts/{}/editar", lead.id))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("client.kind", "person")
        .equals("client.document", Value::Null);
    let form = json!({ "kind": "company", "name": "Padaria Teste Ltda.", "document": CNPJ });
    save(&app, &admin, &lead, form).await.assert_redirect();
    let company = Contact::find_or_fail(lead.id).await?;
    assert_eq!((company.is_company, company.contact_type.as_str()), (true, "lead"));
    assert_eq!(company.email, None);

    // Back to a person: the CNPJ no longer fits, and a stored number cannot be left out.
    for document in [CNPJ, ""] {
        let form = json!({ "kind": "person", "name": "Padaria Teste", "document": document });
        save(&app, &admin, &lead, form).await.assert_invalid(&["document"]);
    }
    Ok(())
}

#[laravel::test]
async fn an_emptied_address_goes_away_and_a_new_document_does_not_keep_the_old_one(
    app: Application,
) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let marina = registered(&app, &admin, firm_id, person("Marina Teste", CPF)).await?;
    let form = json!({ "kind": "person", "name": "Marina Teste", "document": OTHER_CPF });
    save(&app, &admin, &marina, form).await.assert_redirect();
    app.get(format!("/erp/crm/contacts/{}/editar", marina.id))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("client.document", OTHER_CPF)
        .equals("client.address", Value::Null);
    Ok(())
}

#[laravel::test]
async fn an_anonymized_contact_cannot_be_edited(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let gone = create!(Contact::factory() { firm_id: firm_id, name: "Contato eliminado" }).await?;
    db::query!("UPDATE contacts SET anonymized_at = now() WHERE id = {gone.id}")
        .update()
        .await?;
    app.get(format!("/erp/crm/contacts/{}/editar", gone.id))
        .acting_as(&admin)
        .await
        .assert_not_found();
    save(&app, &admin, &gone, person("De volta", CPF))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn the_address_of_the_portal_login_needs_the_portal_permission(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let firm = Firm::find_or_fail(firm_id).await?;
    let marina = registered(&app, &admin, firm_id, person("Marina Teste", CPF)).await?;
    let _mail = mail::fake();
    let invitation = portal::Invitation {
        actor_user_id: admin.id,
        ip: None,
        user_agent: None,
        portal_origin: "https://actaz.test",
    };
    let email = marina.email.as_deref().expect("e-mail");
    portal::invite_contact(&firm, &marina, email, invitation).await?;
    let clerk = member_with_permissions(&firm, &["crm.contacts.view", "crm.contacts.manage"]).await?;

    let moved = with(person("Marina Teste", CPF), json!({ "email": "nova@exemplo.com.br" }));
    save(&app, &clerk, &marina, moved.clone())
        .await
        .assert_invalid(&["email"]);
    let renamed = person("Marina Silva Teste", CPF);
    save(&app, &clerk, &marina, renamed).await.assert_redirect();
    save(&app, &admin, &marina, moved).await.assert_redirect();
    let email = Contact::find_or_fail(marina.id).await?.email;
    assert_eq!(email.as_deref(), Some("nova@exemplo.com.br"));
    Ok(())
}

#[laravel::test]
async fn a_form_opened_before_another_save_brings_nothing_back(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let marina = registered(&app, &admin, firm_id, person("Marina Teste", CPF)).await?;
    let opened = client_registration::revision(firm_id, marina.id).await?;
    app.get(format!("/erp/crm/contacts/{}/editar", marina.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("client.revision", opened.clone());

    // Somebody corrects only the CPF, which is stored beside the contact.
    save(&app, &admin, &marina, person("Marina Teste", OTHER_CPF))
        .await
        .assert_redirect();
    let new_phone = json!({ "phone": "(11) 95555-0000", "revision": opened });
    for form in [
        with(person("Marina Teste", CPF), new_phone),
        person("Marina Teste", CPF),
    ] {
        save_as_of(&app, &admin, &marina, form)
            .await
            .assert_invalid_messages(&[("revision", "Recarregue a página")]);
    }
    assert_eq!(number_of(&marina).await?.as_deref(), Some("11144477735"));
    let phone = Contact::find_or_fail(marina.id).await?.phone;
    assert_eq!(phone.as_deref(), Some("(11) 91234-5678"));
    Ok(())
}
