use app::models::{Contact, Firm, FirmUser, User};
use laravel::testing::prelude::*;
use laravel::{db, model::create};
use serde_json::Value;

mod assistant;
mod supervisors;

struct Demo {
    firm: Firm,
    admin: User,
    lawyer: User,
    assistant: User,
    supervisor_id: i64,
    assistant_id: i64,
    profile_id: i64,
}

async fn user(prefix: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{prefix}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn demo() -> laravel::Result<Demo> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    let lawyer = user("autonomo").await?;
    let assistant = user("supervisionado").await?;
    let member = FirmUser::active_in_firm(assistant.id, firm.id).await?.unwrap();
    Ok(Demo {
        supervisor_id: member.supervisor_membership_id.unwrap(),
        assistant_id: member.id,
        profile_id: member.profile_id,
        firm,
        admin,
        lawyer,
        assistant,
    })
}

async fn opportunity(app: &Application, demo: &Demo) -> laravel::Result<(i64, i64)> {
    app.post("/erp/crm/contacts")
        .acting_as(&demo.admin)
        .form([("name", "Contato de teste"), ("subject", "Assunto restrito")])
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let firm_id = demo.firm.id;
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id))
        .first_or_fail()
        .await?;
    let contact_id = contact.id;
    let id = db::query!(
        "UPDATE opportunities SET responsible_member_id = {demo.supervisor_id}
        WHERE firm_id = {firm_id} AND contact_id = {contact_id} RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok((contact_id, id))
}

async fn assign(app: &Application, demo: &Demo, id: i64) {
    app.put(format!("/erp/crm/oportunidades/{id}/assistente"))
        .acting_as(&demo.lawyer)
        .json(json!({"assistant_membership_id": demo.assistant_id}))
        .await
        .assert_redirect();
}

async fn foreign_member(profile_id: i64) -> laravel::Result<FirmUser> {
    let firm = create!(Firm::factory() {}).await?;
    let user = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id,
        active: true
    })
    .await
}

/// A second supervised member under the same supervisor. The assistant role is not granted to them.
async fn supervised_peer(demo: &Demo) -> laravel::Result<User> {
    let user = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: demo.firm.id,
        user_id: user.id,
        profile_id: demo.profile_id,
        active: true,
        supervision_kind: Some("advogado_supervisionado".to_owned()),
        supervisor_membership_id: Some(demo.supervisor_id),
    })
    .await?;
    Ok(user)
}

/// Metadata of the newest activity row for this action and subject, compared as a whole JSON value.
async fn last_activity(firm_id: i64, action: &str, subject_id: i64) -> laravel::Result<Value> {
    let raw = db::query!(
        "SELECT metadata::text FROM activity_log
        WHERE firm_id = {firm_id} AND action = {action} AND subject_id = {subject_id}
        ORDER BY id DESC LIMIT 1"
    )
    .scalar::<String>()
    .await?
    .expect("activity row");
    Ok(serde_json::from_str(&raw).expect("metadata is JSON"))
}

async fn stage(firm_id: i64, name: &str) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT id FROM funnel_stages WHERE firm_id = {firm_id} AND name = {name}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}
