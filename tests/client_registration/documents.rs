//! The same CPF or CNPJ on two contacts.

use super::*;

#[laravel::test]
async fn the_same_document_names_the_other_contact_and_can_be_confirmed(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let first = registered(&app, &admin, firm_id, person("Marina Teste", CPF)).await?;

    app.post("/erp/crm/contatos/mesmo-documento")
        .acting_as(&admin)
        .json(json!({ "document": "52998224725" }))
        .await
        .assert_ok()
        .assert_json(json!({
            "contacts": [{ "id": first.id, "name": "Marina Teste", "contact_type": "client" }]
        }));
    let form = person("Marina T. Teste", CPF);
    register(&app, &admin, form.clone())
        .await
        .assert_invalid(&["confirm_same_document"]);
    register(&app, &admin, with(form, json!({ "confirm_same_document": true })))
        .await
        .assert_redirect();
    let second = named(firm_id, "Marina T. Teste").await?;
    assert_eq!(number_of(&second).await?, number_of(&first).await?);

    // An edit asks again only when the number changes, and never about the contact itself.
    save(&app, &admin, &second, person("Marina Tereza Teste", CPF))
        .await
        .assert_redirect();
    let third = registered(&app, &admin, firm_id, person("Outra Pessoa", OTHER_CPF)).await?;
    save(&app, &admin, &third, person("Outra Pessoa", CPF))
        .await
        .assert_invalid(&["confirm_same_document"]);
    Ok(())
}

#[laravel::test]
async fn a_cnpj_with_letters_is_found_too(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let form = json!({ "kind": "company", "name": "Padaria Teste Ltda.", "document": CNPJ_WITH_LETTERS });
    let bakery = registered(&app, &admin, firm_id, form).await?;
    app.post("/erp/crm/contatos/mesmo-documento")
        .acting_as(&admin)
        .json(json!({ "document": "12abc34501de35" }))
        .await
        .assert_ok()
        .assert_json_path("contacts.0.id", bakery.id);
    app.post("/erp/crm/contatos/mesmo-documento")
        .acting_as(&admin)
        .json(json!({ "document": "12abc34501de35", "contact_id": bakery.id }))
        .await
        .assert_ok()
        .assert_json(json!({ "contacts": [] }));
    Ok(())
}

#[laravel::test]
async fn a_merge_brings_the_document_with_its_kind(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let form = json!({
        "kind": "company", "name": "Padaria Teste Ltda.", "document": CNPJ, "contact_person": "Joana Teste",
    });
    let source = registered(&app, &admin, firm_id, form).await?;
    let target = create!(Contact::factory() { firm_id: firm_id, contact_type: "client", name: "Padaria" }).await?;
    app.post(format!("/erp/crm/contatos/{}/mesclar", source.id))
        .acting_as(&admin)
        .json(json!({ "target_contact_id": target.id }))
        .await
        .assert_redirect();
    let merged = Contact::find_or_fail(target.id).await?;
    assert!(merged.is_company);
    assert_eq!(merged.contact_person.as_deref(), Some("Joana Teste"));
    assert_eq!(number_of(&merged).await?.as_deref(), Some("11222333000181"));
    Ok(())
}

/// The number of the selected contact stays, also when it still waits for a person.
#[laravel::test]
async fn a_merge_keeps_the_old_number_that_waits_for_a_person(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    for (of_target, kept) in [(None, "••••8901"), (Some("10987654321"), "••••4321")] {
        let source = create!(Contact::factory() { firm_id: firm_id, contact_type: "client" }).await?;
        let target = create!(Contact::factory() { firm_id: firm_id, contact_type: "client" }).await?;
        old_number(&source, "12345678901").await?;
        if let Some(number) = of_target {
            old_number(&target, number).await?;
        }
        app.post(format!("/erp/crm/contatos/{}/mesclar", source.id))
            .acting_as(&admin)
            .json(json!({ "target_contact_id": target.id }))
            .await
            .assert_redirect();
        let left = client_documents::number_to_review(firm_id, target.id).await?;
        assert_eq!(left.as_deref(), Some(kept));
    }
    Ok(())
}

/// One value that no key opens does not stop the pages that show it, and the form can replace it.
#[laravel::test]
async fn an_unreadable_number_counts_as_missing(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let marina = registered(&app, &admin, firm_id, person("Marina Teste", CPF)).await?;
    db::query!("UPDATE finance_contact_documents SET document_encrypted = 'ilegível' WHERE contact_id = {marina.id}")
        .update()
        .await?;
    db::query!("UPDATE contacts SET tax_document_encrypted = 'ilegível' WHERE id = {marina.id}")
        .update()
        .await?;
    let page = format!("/erp/crm/contacts/{}", marina.id);
    for path in [
        page.clone(),
        format!("{page}/editar"),
        "/erp/financeiro/retencao".to_owned(),
    ] {
        app.get(&path).acting_as(&admin).await.assert_ok();
    }
    save(&app, &admin, &marina, person("Marina Teste", CPF))
        .await
        .assert_redirect();
    assert_eq!(number_of(&marina).await?.as_deref(), Some("52998224725"));
    assert_eq!(client_documents::number_to_review(firm_id, marina.id).await?, None);
    Ok(())
}

async fn merge_into(app: &Application, admin: &User, source: &Contact, target: &Contact) {
    app.post(format!("/erp/crm/contatos/{}/mesclar", source.id))
        .acting_as(admin)
        .json(json!({ "target_contact_id": target.id }))
        .await
        .assert_redirect();
}

/// A value that no key opens is no number, so it never pushes a good one out.
#[laravel::test]
async fn a_merge_takes_the_number_that_can_be_read(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    for unreadable_is_target in [true, false] {
        let good = create!(Contact::factory() { firm_id: firm_id, contact_type: "client" }).await?;
        let bad = create!(Contact::factory() { firm_id: firm_id, contact_type: "client" }).await?;
        for (contact, number) in [(&good, CNPJ), (&bad, CPF)] {
            let document = ClientDocument::parse(number).unwrap();
            client_documents::save(firm_id, contact.id, &document, client_documents::Writer::default()).await?;
            old_number(contact, "12345678901").await?;
        }
        db::query!("UPDATE finance_contact_documents SET document_encrypted = 'ilegível' WHERE contact_id = {bad.id}")
            .update()
            .await?;
        db::query!("UPDATE contacts SET tax_document_encrypted = 'ilegível' WHERE id = {bad.id}")
            .update()
            .await?;
        let (source, target) = if unreadable_is_target {
            (&good, &bad)
        } else {
            (&bad, &good)
        };
        merge_into(&app, &admin, source, target).await;
        assert_eq!(number_of(target).await?.as_deref(), Some("11222333000181"));
        let left = client_documents::number_to_review(firm_id, target.id).await?;
        assert_eq!(left.as_deref(), Some("••••8901"));
    }
    Ok(())
}
