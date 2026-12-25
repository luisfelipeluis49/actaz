//! "Novo cliente", "Editar" and the one place for the CPF or CNPJ of a contact (#519, ADR 0096).

mod documents;
mod editing;
mod migration;

use app::models::{Contact, Firm, User};
use app::services::client_documents::{self, ClientDocument};
use app::services::client_registration;
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use crate::common::crm::{seed, user};
use crate::common::members::member_with_permissions;

const CPF: &str = "529.982.247-25";
const OTHER_CPF: &str = "111.444.777-35";
const CNPJ: &str = "11.222.333/0001-81";
const CNPJ_WITH_LETTERS: &str = "12.ABC.345/01DE-35";
const SAO_PAULO: &str = "3550308";

/// The form of a person with everything filled in.
fn person(name: &str, document: &str) -> Value {
    json!({
        "kind": "person", "name": name, "email": "marina@exemplo.com.br", "phone": "(11) 91234-5678",
        "document": document, "address_postal_code": "01000-000", "address_street": "Rua das Acácias",
        "address_number": "10", "address_complement": "apto 2", "address_district": "Centro",
        "address_city_ibge": SAO_PAULO,
    })
}

fn with(mut form: Value, changes: Value) -> Value {
    let fields = form.as_object_mut().unwrap();
    fields.extend(changes.as_object().unwrap().clone());
    form
}

async fn register(app: &Application, actor: &User, form: Value) -> TestResponse {
    app.post("/erp/crm/clientes").acting_as(actor).json(form).await
}

/// Saves the form as a page that was opened just now sends it.
async fn save(app: &Application, actor: &User, contact: &Contact, form: Value) -> TestResponse {
    let revision = client_registration::revision(contact.firm_id, contact.id)
        .await
        .unwrap();
    save_as_of(app, actor, contact, with(form, json!({ "revision": revision }))).await
}

async fn save_as_of(app: &Application, actor: &User, contact: &Contact, form: Value) -> TestResponse {
    app.put(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(actor)
        .json(form)
        .await
}

async fn named(firm_id: i64, name: &str) -> laravel::Result<Contact> {
    Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.eq(name))
        .first_or_fail()
        .await
}

async fn registered(app: &Application, actor: &User, firm_id: i64, form: Value) -> laravel::Result<Contact> {
    let name = form["name"].as_str().unwrap().to_owned();
    register(app, actor, form).await.assert_redirect();
    named(firm_id, &name).await
}

async fn number_of(contact: &Contact) -> laravel::Result<Option<String>> {
    let document = client_documents::find(contact.firm_id, contact.id).await?;
    Ok(document.map(|document| document.number().to_owned()))
}

/// A number as the retention page and the captures kept it on the contact before ADR 0096.
async fn old_number(contact: &Contact, number: &str) -> laravel::Result<()> {
    let encrypted = laravel::crypt::encrypt_string(number)?;
    db::query!("UPDATE contacts SET tax_document_encrypted = {encrypted} WHERE id = {contact.id}")
        .update()
        .await?;
    Ok(())
}

/// Everything the activity log says about the contact, as text.
async fn log_of(contact: &Contact) -> laravel::Result<String> {
    let rows = db::query!(
        "SELECT action, metadata FROM activity_log WHERE firm_id = {contact.firm_id} AND subject_id = {contact.id}
         AND subject_type = 'Contact' ORDER BY id"
    )
    .select_as::<(String, Value)>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|(action, metadata)| format!("{action} {metadata}\n"))
        .collect())
}

#[laravel::test]
async fn a_client_is_registered_without_a_lead(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    app.get("/erp/crm/clientes/novo")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/ClientForm")
        .equals("client", Value::Null);

    let marina = registered(&app, &admin, firm_id, person("Marina Teste", CPF)).await?;
    assert_eq!(
        (marina.contact_type.as_str(), marina.status.as_str()),
        ("client", "active")
    );
    assert!(!marina.is_company);
    app.get(format!("/erp/crm/contacts/{}", marina.id))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can_edit", true)
        .equals("document", CPF)
        .equals(
            "address",
            "Rua das Acácias, 10, apto 2, Centro, São Paulo/SP, CEP 01000-000",
        );
    // A client who is no lead has no deal in the funnel.
    let deals = db::query!("SELECT count(*) FROM opportunities WHERE contact_id = {marina.id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(deals, Some(0));
    let log = log_of(&marina).await?;
    assert!(log.contains("contact.created") && log.contains("finance.payer_document.updated"));
    for secret in ["52998224725", CPF, "Marina", "Acácias"] {
        assert!(!log.contains(secret), "{log}");
    }
    Ok(())
}

#[laravel::test]
async fn a_company_has_a_cnpj_and_a_person_to_talk_to(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let form = json!({
        "kind": "company", "name": "Padaria Teste Ltda.", "document": CNPJ_WITH_LETTERS.to_lowercase(),
        "contact_person": "Joana Teste", "another": true,
    });
    register(&app, &admin, form)
        .await
        .assert_redirect_to("/erp/crm/clientes/novo");
    let bakery = named(firm_id, "Padaria Teste Ltda.").await?;
    assert!(bakery.is_company);
    assert_eq!(bakery.contact_person.as_deref(), Some("Joana Teste"));
    assert_eq!(number_of(&bakery).await?.as_deref(), Some("12ABC34501DE35"));
    Ok(())
}

#[laravel::test]
async fn every_wrong_field_is_named_at_once(app: Application) -> laravel::Result<()> {
    seed().await?;
    let admin = user("admin").await?;
    let form = with(
        person("Marina Teste", "111.111.111-11"),
        json!({ "address_street": "", "address_city_ibge": "" }),
    );
    register(&app, &admin, form)
        .await
        .assert_invalid(&["document", "address_street", "address_city_ibge"]);
    for (kind, document) in [("person", CNPJ), ("company", CPF), ("company", "11.222.333/0001-00")] {
        let form = json!({ "kind": kind, "name": "Marina Teste", "document": document });
        register(&app, &admin, form).await.assert_invalid(&["document"]);
    }
    // The address is kept beside the document.
    let form = with(person("Marina Teste", CPF), json!({ "document": "" }));
    register(&app, &admin, form).await.assert_invalid(&["document"]);
    app.assert_database_missing("contacts", json!({ "name": "Marina Teste" }))
        .await;
    Ok(())
}

#[laravel::test]
async fn only_those_who_manage_contacts_register_and_read_the_whole_document(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let marina = registered(&app, &admin, firm_id, person("Marina Teste", CPF)).await?;
    let firm = Firm::find_or_fail(firm_id).await?;
    let reader = member_with_permissions(&firm, &["crm.contacts.view"]).await?;

    app.get(format!("/erp/crm/contacts/{}", marina.id))
        .acting_as(&reader)
        .await
        .assert_ok()
        .assert_dont_see("529.982")
        .assert_inertia()
        .equals("can_edit", false)
        .equals("document", "••••4725")
        .equals("address", Value::Null);
    app.get("/erp/crm/clientes/novo")
        .acting_as(&reader)
        .await
        .assert_forbidden();
    app.get(format!("/erp/crm/contacts/{}/editar", marina.id))
        .acting_as(&reader)
        .await
        .assert_forbidden();
    register(&app, &reader, person("Outra", OTHER_CPF))
        .await
        .assert_forbidden();
    save(&app, &reader, &marina, person("Outra", CPF))
        .await
        .assert_forbidden();
    app.post("/erp/crm/contatos/mesmo-documento")
        .acting_as(&reader)
        .json(json!({ "document": CPF }))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn another_firm_finds_nothing(app: Application) -> laravel::Result<()> {
    seed().await?;
    let admin = user("admin").await?;
    let foreign_firm = create!(Firm::factory() {}).await?;
    let foreign = create!(Contact::factory() { firm_id: foreign_firm.id, name: "Cliente alheio" }).await?;
    let document = ClientDocument::parse(CPF).unwrap();
    client_documents::save(
        foreign_firm.id,
        foreign.id,
        &document,
        client_documents::Writer::default(),
    )
    .await?;

    app.get(format!("/erp/crm/contacts/{}/editar", foreign.id))
        .acting_as(&admin)
        .await
        .assert_not_found();
    save(&app, &admin, &foreign, person("Tomado", CPF))
        .await
        .assert_not_found();
    app.post("/erp/crm/contatos/mesmo-documento")
        .acting_as(&admin)
        .json(json!({ "document": CPF }))
        .await
        .assert_ok()
        .assert_json(json!({ "contacts": [] }));
    Ok(())
}
