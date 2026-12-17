use app::models::{Contact, Firm, ProfilePermission, User};
use app::services::finance;
use laravel::db::query;
use laravel::model::create;
use laravel::time::civil::Date;
use std::str::FromStr;

mod cash_flow;
mod outbox;
mod reminders;
mod rules;

const TITLES: &str = "/erp/financeiro/titulos";

fn date(value: &str) -> Date {
    Date::from_str(value).expect("valid test date")
}

async fn setup() -> laravel::Result<(Firm, User, User, User)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    let supervised = user("supervisionado").await?;
    let collaborator = user("colaborador").await?;
    Ok((firm, admin, supervised, collaborator))
}

async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn member_id(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn grant_permission(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let permission_id = query!("SELECT id FROM permissions WHERE key={key}")
        .scalar::<i64>()
        .await?
        .unwrap();
    if !query!("SELECT EXISTS(SELECT 1 FROM profile_permission WHERE profile_id={profile_id} AND permission_id={permission_id})")
        .scalar::<bool>()
        .await?
        .unwrap_or(false)
    {
        create!(ProfilePermission { profile_id, permission_id }).await?;
    }
    Ok(())
}

async fn account(firm_id: i64, actor: &User, name: &str) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name,
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id: actor.id,
        },
    )
    .await
}

async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn contact(firm_id: i64, name: &str, email: bool, phone: bool) -> laravel::Result<i64> {
    let contact = create!(Contact::factory() {
        firm_id,
        contact_type: "client",
        name,
        email: email.then(|| format!("{}@example.com", name.replace(' ', "."))),
        phone: phone.then(|| "+5511999999999".to_owned()),
    })
    .await?;
    Ok(contact.id)
}

#[allow(clippy::too_many_arguments)]
async fn title(
    firm_id: i64,
    actor: &User,
    kind: &str,
    category_id: i64,
    amount_cents: i64,
    due_on: &str,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
    description: &str,
    document_number: Option<&str>,
    default_account_id: Option<i64>,
) -> laravel::Result<i64> {
    let ids = finance::create_titles(
        firm_id,
        finance::NewTitle {
            kind,
            category_id,
            default_account_id,
            contact_id,
            legal_case_id,
            description,
            document_number,
            issued_on: "2027-01-01",
            due_on,
            competence_month: "2027-01-01",
            amount_cents,
            installments: 1,
            created_by: member_id(firm_id, actor.id).await?,
            audit_user_id: actor.id,
        },
    )
    .await?;
    Ok(ids[0])
}

async fn entry(
    firm_id: i64,
    actor: &User,
    account_id: i64,
    category_id: i64,
    amount_cents: i64,
    direction: &str,
    occurred_on: &str,
) -> laravel::Result<i64> {
    finance::create_entry(
        firm_id,
        finance::NewEntry {
            account_id,
            category_id,
            amount_cents,
            direction,
            occurred_on,
            competence_month: "2027-03-01",
            description: "Lançamento de fluxo",
            contact_id: None,
            legal_case_id: None,
            created_by: member_id(firm_id, actor.id).await?,
            audit_user_id: actor.id,
        },
    )
    .await
}
