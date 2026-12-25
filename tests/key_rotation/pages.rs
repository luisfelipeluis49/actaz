//! What docs/deploy.md ("Change of APP_KEY") tells the operator to do with a value that is lost for good.

use app::models::Contact;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::{app_with_previous_key, lost, member};
use crate::common::members::{ADMIN_EMAIL, seeded_user};

#[laravel::test(app = app_with_previous_key)]
async fn a_lost_cpf_is_typed_again_on_the_page_of_the_client(app: Application) -> laravel::Result<()> {
    let member = member().await?;
    let firm_id = member.firm_id;
    let contact = create!(Contact::factory() { firm_id: firm_id }).await?;
    let lost = lost()?;
    db::query!(
        "INSERT INTO finance_contact_documents
             (firm_id, contact_id, document_kind, document_encrypted, address_encrypted, updated_by)
         VALUES ({firm_id}, {contact.id}, 'cpf', {lost}, {lost}, {member.id})"
    )
    .insert()
    .await?;
    app.command("sealed:rotate-keys").await.assert_exit_code(1);
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let page = format!("/erp/crm/contacts/{}", contact.id);

    let form = app.get(format!("{page}/editar")).acting_as(&admin).await;
    let form = form.assert_ok().assert_inertia();
    let revision = form
        .prop("client.revision")
        .and_then(|revision| revision.as_str())
        .expect("revision");
    app.put(&page)
        .form([
            ("kind", "person"),
            ("name", "Cliente Teste"),
            ("document", "123.456.789-09"),
            ("revision", revision),
        ])
        .acting_as(&admin)
        .await
        .assert_redirect_to(&page);

    app.command("sealed:rotate-keys").await.assert_exit_code(0);
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn a_lost_optional_text_is_emptied_in_the_database(app: Application) -> laravel::Result<()> {
    let contact = create!(Contact::factory() { firm_id: member().await?.firm_id }).await?;
    let lost = lost()?;
    db::query!("UPDATE contacts SET subject = {lost} WHERE id = {contact.id}")
        .update()
        .await?;
    app.command("sealed:rotate-keys").await.assert_exit_code(1);

    db::query!("UPDATE contacts SET subject = NULL WHERE id = {contact.id}")
        .update()
        .await?;

    let admin = seeded_user(ADMIN_EMAIL).await?;
    app.get(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(&admin)
        .await
        .assert_ok();
    app.command("sealed:rotate-keys").await.assert_exit_code(0);
    Ok(())
}
