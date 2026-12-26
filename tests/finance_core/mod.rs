use app::models::{Firm, ProfilePermission, User};
use app::services::finance;
use laravel::db::{self, query};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

mod access;
mod accounts;
mod constraints;
mod entries;
mod receiving;
mod settings;
mod unreadable;

const PATH: &str = "/erp/financeiro";

/// With the clock after the movements of the test: a later one would be forecast.
async fn setup_on(app: &Application, day: &str) -> laravel::Result<(Firm, User, User, User, User)> {
    app.travel_to(format!("{day}T15:00:00Z").parse::<Timestamp>()?);
    setup().await
}

async fn setup() -> laravel::Result<(Firm, User, User, User, User)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = seeded_user("admin").await?;
    let autonomous = seeded_user("autonomo").await?;
    let supervised = seeded_user("supervisionado").await?;
    let collaborator = seeded_user("colaborador").await?;
    Ok((firm, admin, autonomous, supervised, collaborator))
}

async fn seeded_user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn member_id(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn grant_permission(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let permission_id = query!("SELECT id FROM permissions WHERE key = {key}")
        .scalar::<i64>()
        .await?
        .unwrap();
    if !query!("SELECT EXISTS (SELECT 1 FROM profile_permission WHERE profile_id = {profile_id} AND permission_id = {permission_id})")
        .scalar::<bool>().await?.unwrap_or(false)
    {
        create!(ProfilePermission { profile_id, permission_id }).await?;
    }
    Ok(())
}

async fn account(firm_id: i64, label: &str, opening: i64) -> laravel::Result<i64> {
    let admin = seeded_user("admin").await?;
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: label,
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: opening,
            opened_on: "2027-04-01",
            audit_user_id: admin.id,
        },
    )
    .await
}

async fn category_id(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id = {firm_id} AND code = {code}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn direct_transfer_pair(
    firm_id: i64,
    accounts: [i64; 2],
    category_id: i64,
    member_id: i64,
    amounts: [i64; 2],
    second_direction: &str,
) -> laravel::Result<()> {
    let group_id = query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .unwrap();
    direct_transfer_pair_with_group(
        firm_id,
        accounts,
        category_id,
        member_id,
        amounts,
        second_direction,
        &group_id,
    )
    .await
}

async fn direct_transfer_pair_with_group(
    firm_id: i64,
    accounts: [i64; 2],
    category_id: i64,
    member_id: i64,
    amounts: [i64; 2],
    second_direction: &str,
    group_id: &str,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        for (account, amount, direction) in [
            (accounts[0], amounts[0], "saida"),
            (accounts[1], amounts[1], second_direction),
        ] {
            tx.query(
                "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
                direction, occurred_on, competence_month, description, created_by, transfer_group_id)
                VALUES ($1, $2, $3, $4, $5, '2027-04-01', '2027-04-01', 'plain', $6, $7::uuid)",
            )
            .bind(firm_id)
            .bind(account)
            .bind(category_id)
            .bind(amount)
            .bind(direction)
            .bind(member_id)
            .bind(group_id)
            .insert()
            .await?;
        }
        tx.query("SET CONSTRAINTS finance_transfer_group_check IMMEDIATE")
            .statement()
            .await?;
        Ok(())
    })
    .await
}

/// An `entrada` on 2027-04-01 with no contact or case; override fields with `..`.
fn new_entry<'a>(
    account_id: i64,
    category_id: i64,
    amount_cents: i64,
    description: &'a str,
    created_by: i64,
    audit_user_id: i64,
) -> finance::NewEntry<'a> {
    finance::NewEntry {
        account_id,
        category_id,
        amount_cents,
        direction: "entrada",
        occurred_on: "2027-04-01",
        competence_month: "2027-04-01",
        description,
        contact_id: None,
        legal_case_id: None,
        created_by,
        audit_user_id,
    }
}
