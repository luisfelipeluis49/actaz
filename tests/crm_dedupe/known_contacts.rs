//! A member types a lead that the firm already knows (#519): the member decides, and nothing typed is lost.

use app::models::{Contact, User};
use laravel::db::query;
use laravel::testing::prelude::*;
use laravel::testing::{TestRequest, TestResponse};

use super::{contact, member, seed, submission};

pub(super) const EMAIL: &str = "conhecida@example.test";
pub(super) const PHONE: &str = "(31) 97777-0011";

pub(super) fn type_lead(app: &Application, user: &User, extra: serde_json::Value) -> TestRequest {
    let mut lead = json!({
        "name": "Maria S. Souza",
        "email": EMAIL.to_uppercase(),
        "phone": "(31) 7777-0011",
        "subject": "Partilha de bens",
        "description": "Quer rever o acordo.",
    });
    lead.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    app.post("/erp/crm/contacts")
        .from("/erp/crm/triagem")
        .acting_as(user)
        .json(lead)
}

/// The known contact, taken in by a member, with the three reminders of their first matter.
pub(super) async fn known(app: &Application, firm_id: i64, user: &User) -> laravel::Result<Contact> {
    app.post("/erp/crm/contacts")
        .acting_as(user)
        .form([("name", "Maria Souza"), ("email", EMAIL), ("phone", PHONE)])
        .await
        .assert_redirect_to("/erp/crm/contacts");
    contact(firm_id, EMAIL).await
}

async fn count(sql: &'static str, firm_id: i64, contact_id: i64) -> laravel::Result<i64> {
    laravel::db::transaction(async |tx| tx.query(sql).bind(firm_id).bind(contact_id).scalar::<i64>().await)
        .await
        .map(Option::unwrap_or_default)
}

pub(super) async fn pending_follow_ups(firm_id: i64, contact_id: i64) -> laravel::Result<i64> {
    let sql = "SELECT count(*) FROM follow_ups WHERE firm_id = $1 AND contact_id = $2 AND status = 'pending'";
    count(sql, firm_id, contact_id).await
}

pub(super) async fn matters(firm_id: i64, contact_id: i64) -> laravel::Result<i64> {
    let sql = "SELECT count(*) FROM opportunities WHERE firm_id = $1 AND contact_id = $2";
    count(sql, firm_id, contact_id).await
}

pub(super) async fn contacts_of(firm_id: i64) -> laravel::Result<u64> {
    Contact::query().filter(Contact::firm_id.eq(firm_id)).count().await
}

pub(super) fn assert_asked(response: &TestResponse) {
    response.assert_status(422);
    assert!(response.json()["errors"]["known_contact"].is_array());
}

#[laravel::test]
async fn a_known_person_is_asked_about_before_anything_is_saved(app: Application) -> laravel::Result<()> {
    let (firm_id, admin) = (seed().await?, member("admin").await?);
    let maria = known(&app, firm_id, &admin).await?;
    let before = contacts_of(firm_id).await?;

    assert_asked(&type_lead(&app, &admin, json!({})).await);

    assert_eq!(contacts_of(firm_id).await?, before);
    assert_eq!(matters(firm_id, maria.id).await?, 1);
    assert_eq!(pending_follow_ups(firm_id, maria.id).await?, 3);
    let notes = "SELECT count(*) FROM contact_interactions WHERE firm_id = $1 AND contact_id = $2";
    assert_eq!(count(notes, firm_id, maria.id).await?, 0);
    Ok(())
}

/// As a browser does it: the refusal leads back to the page.
fn type_in_the_page(app: &Application, user: &User) -> TestRequest {
    app.post("/erp/crm/contacts")
        .from("/erp/crm/triagem")
        .acting_as(user)
        .form([("name", "M. Souza"), ("phone", "553177770011")])
        .follow_redirects()
}

#[laravel::test]
async fn the_page_shows_who_the_known_contact_is(app: Application) -> laravel::Result<()> {
    let (firm_id, admin) = (seed().await?, member("admin").await?);
    let maria = known(&app, firm_id, &admin).await?;

    type_in_the_page(&app, &admin)
        .await
        .assert_ok()
        .assert_inertia()
        .flash("known_contacts.0.id", maria.id)
        .flash("known_contacts.0.name", "Maria Souza")
        .flash("known_contacts.0.matched_by", "phone")
        .missing_flash("known_contacts.1");
    Ok(())
}

/// A member who may add contacts but not read them.
pub(super) async fn typist_without_access(firm_id: i64) -> laravel::Result<User> {
    let typist = member("colaborador").await?;
    query!(
        "DELETE FROM profile_permission pp USING permissions p, firm_user fu
         WHERE pp.permission_id = p.id AND p.key = 'crm.contacts.view'
           AND pp.profile_id = fu.profile_id AND fu.firm_id = {firm_id} AND fu.user_id = {typist.id}"
    )
    .delete()
    .await?;
    Ok(typist)
}

#[laravel::test]
async fn a_member_without_access_to_contacts_learns_only_that_one_exists(app: Application) -> laravel::Result<()> {
    let (firm_id, admin) = (seed().await?, member("admin").await?);
    known(&app, firm_id, &admin).await?;
    let typist = typist_without_access(firm_id).await?;

    let response = type_lead(&app, &typist, json!({})).await;

    assert_asked(&response);
    assert!(!response.text().contains("Maria Souza"));
    type_in_the_page(&app, &typist)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/Triage")
        .missing_flash("known_contacts");
    Ok(())
}

#[laravel::test]
async fn a_new_matter_keeps_what_was_typed_and_the_other_reminders(app: Application) -> laravel::Result<()> {
    let (firm_id, admin) = (seed().await?, member("admin").await?);
    let maria = known(&app, firm_id, &admin).await?;
    let before = contacts_of(firm_id).await?;

    let answer = json!({
        "existing_contact_id": maria.id,
        "newsletter": true,
        "channel": "telefone",
        "consent_text_version": "2026-12-04.v1",
    });
    type_lead(&app, &admin, answer)
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{}", maria.id));

    assert_eq!(contacts_of(firm_id).await?, before);
    assert_eq!(contact(firm_id, EMAIL).await?.name, "Maria Souza");
    assert_eq!(matters(firm_id, maria.id).await?, 2);
    app.assert_database_has(
        "contact_consents",
        json!({ "firm_id": firm_id, "contact_id": maria.id, "purpose": "newsletter", "authorized_address": EMAIL }),
    )
    .await;
    assert_eq!(pending_follow_ups(firm_id, maria.id).await?, 3);
    app.get(format!("/erp/crm/contacts/{}", maria.id))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("interactions.data.0.direction", "interna")
        .equals("interactions.data.0.kind", "nota")
        .equals(
            "interactions.data.0.summary",
            "Novo assunto de um contato já cadastrado.\nNome informado: Maria S. Souza\n\
             E-mail informado: CONHECIDA@EXAMPLE.TEST\nTelefone informado: (31) 7777-0011\n\
             Assunto: Partilha de bens\nDescrição: Quer rever o acordo.",
        );
    assert_log_has_no_personal_data(firm_id, maria.id).await
}

async fn assert_log_has_no_personal_data(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let details = query!(
        "SELECT to_jsonb(activity_log)::text FROM activity_log
         WHERE firm_id = {firm_id} AND action = 'crm.contact.matter_added' AND subject_id = {contact_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    for private in ["Souza", "7777", "CONHECIDA", "conhecida", "Partilha"] {
        assert!(!details.contains(private), "{private}");
    }
    Ok(())
}

#[laravel::test]
async fn only_a_contact_with_the_typed_data_can_be_chosen(app: Application) -> laravel::Result<()> {
    let (firm_id, admin) = (seed().await?, member("admin").await?);
    known(&app, firm_id, &admin).await?;
    submission(&app, "outra@example.test", "11955554444", "0")
        .await
        .assert_redirect_back_without_errors();
    let unrelated = contact(firm_id, "outra@example.test").await?;

    assert_asked(&type_lead(&app, &admin, json!({ "existing_contact_id": unrelated.id })).await);

    assert_eq!(matters(firm_id, unrelated.id).await?, 1);
    Ok(())
}

#[laravel::test]
async fn another_person_becomes_a_new_contact_marked_as_possible_duplicate(app: Application) -> laravel::Result<()> {
    let (firm_id, admin) = (seed().await?, member("admin").await?);
    let maria = known(&app, firm_id, &admin).await?;

    type_lead(&app, &admin, json!({ "another_person": true }))
        .await
        .assert_redirect_to("/erp/crm/contacts");

    let other = contact(firm_id, &EMAIL.to_uppercase()).await?;
    assert_ne!(other.id, maria.id);
    assert_eq!(other.name, "Maria S. Souza");
    assert_eq!(pending_follow_ups(firm_id, maria.id).await?, 3);
    app.assert_database_has(
        "channel_capture_entries",
        json!({ "firm_id": firm_id, "contact_id": other.id, "channel": "manual", "potential_duplicate": true }),
    )
    .await;
    Ok(())
}

/// A stranger may type anybody's e-mail in the form of the website: the lead of that person stays as it is.
#[laravel::test]
async fn the_website_form_keeps_the_typed_name_and_cancels_nothing(app: Application) -> laravel::Result<()> {
    let (firm_id, admin) = (seed().await?, member("admin").await?);
    let maria = known(&app, firm_id, &admin).await?;
    let unknown = submission(&app, "nova@example.test", "11955554444", "0").await;

    let response = submission(&app, &EMAIL.to_uppercase(), "553177770011", "0").await;

    super::assert_public_responses_equal(&unknown, &response);
    let entry = contact(firm_id, &EMAIL.to_uppercase()).await?;
    assert_ne!(entry.id, maria.id);
    assert_eq!(entry.name, "Contato Teste");
    assert_eq!(pending_follow_ups(firm_id, maria.id).await?, 3);
    app.assert_database_has(
        "channel_capture_entries",
        json!({ "firm_id": firm_id, "contact_id": entry.id, "channel": "website_form", "potential_duplicate": true }),
    )
    .await;
    Ok(())
}
