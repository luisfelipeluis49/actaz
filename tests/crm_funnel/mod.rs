use app::models::{Contact, Firm, User};
use laravel::db;
use laravel::testing::prelude::*;

mod board;
mod distribution;
mod intake;
mod reopen;

const BOARD: &str = "/erp/crm/funil";

async fn seeded() -> laravel::Result<(Firm, User, User)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    Ok((firm, admin, collaborator))
}

async fn stage(firm_id: i64, name: &str) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT id FROM funnel_stages WHERE firm_id = {firm_id} AND name = {name}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn intake(app: &Application, firm_id: i64, user: &User, name: &str) -> laravel::Result<(i64, i64)> {
    app.post("/erp/crm/contacts")
        .acting_as(user)
        .form([("name", name)])
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.eq(name))
        .first_or_fail()
        .await?;
    let contact_id = contact.id;
    let opportunity =
        db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    Ok((contact_id, opportunity))
}
