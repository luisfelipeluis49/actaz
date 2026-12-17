use app::models::{Contact, Firm, User};
use laravel::{db, model::create};

mod clearance;
mod limits;
mod matching;

async fn seeded() -> laravel::Result<(Firm, User, User, User)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    Ok((
        firm,
        user("admin").await?,
        user("autonomo").await?,
        user("colaborador").await?,
    ))
}

async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn opportunity(firm_id: i64, name: &str) -> laravel::Result<(Contact, i64)> {
    let contact = create!(Contact::factory() { firm_id: firm_id, name: name }).await?;
    let contact_id = contact.id;
    db::transaction(async |tx| {
        app::services::crm_funnel::lock_funnel(tx, firm_id).await?;
        db::query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id} FOR UPDATE")
            .scalar::<i64>()
            .await?;
        app::services::crm_funnel::create_initial_opportunity(
            tx,
            firm_id,
            contact_id,
            laravel::time::civil::date(2026, 12, 4),
            None,
            "outro",
        )
        .await
    })
    .await?;
    let id = db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    Ok((contact, id))
}

async fn client(firm_id: i64, name: &str) -> laravel::Result<Contact> {
    create!(Contact::factory() { firm_id: firm_id, name: name, contact_type: "client", status: "inactive" }).await
}

fn path(id: i64, segment: &str) -> String {
    format!("/erp/crm/funil/oportunidades/{id}/{segment}")
}

const JUSTIFICATION: &str = "Revisão ética concluída com justificativa registrada.";

async fn stage(firm_id: i64, kind: &str) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT id FROM funnel_stages WHERE firm_id = {firm_id} AND kind = {kind}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}
