use crate::common::finance::user;
use app::models::{Firm, ProfilePermission, User};
use app::services::{bank_reconciliation as reconciliation, finance};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;

mod access;
mod concurrency;
mod matching;
mod parser;
mod suggestions;
mod summary;
mod unreadable;
mod upload;

const PATH: &str = "/erp/financeiro/conciliacao";

const OLD_KEY: &str = "fin-prev-key-1234567890123456789";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

async fn setup() -> laravel::Result<(Firm, User, User)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    let viewer = user("supervisionado").await?;
    Ok((firm, admin, viewer))
}

async fn account(firm_id: i64, name: &str, opening: i64) -> laravel::Result<i64> {
    let admin = user("admin").await?;
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name,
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

#[allow(clippy::too_many_arguments)]
async fn entry(
    firm_id: i64,
    account_id: i64,
    category_id: i64,
    amount_cents: i64,
    direction: &str,
    date: &str,
    description: &str,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    finance::create_entry(
        firm_id,
        finance::NewEntry {
            account_id,
            category_id,
            amount_cents,
            direction,
            occurred_on: date,
            competence_month: "2027-04-01",
            description,
            contact_id: None,
            legal_case_id: None,
            created_by,
            audit_user_id,
        },
    )
    .await
}

fn parsed_csv() -> reconciliation::ParsedStatement {
    reconciliation::parse_statement(include_bytes!("../fixtures/ofx/statement.csv")).unwrap()
}

fn one_line_statement(id: &str, amount_cents: i64) -> reconciliation::ParsedStatement {
    reconciliation::ParsedStatement {
        file_kind: "csv",
        period_from: "2027-04-04".to_owned(),
        period_to: "2027-04-04".to_owned(),
        closing_balance_cents: None,
        closing_balance_date: None,
        currency: "BRL".to_owned(),
        bank_account_id: None,
        lines: vec![reconciliation::StatementLine {
            posted_on: "2027-04-04".to_owned(),
            amount_cents,
            bank_txn_id: id.to_owned(),
            memo: "Linha fictícia de teste".to_owned(),
        }],
    }
}

async fn import(
    firm_id: i64,
    account_id: i64,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<reconciliation::ImportResult> {
    reconciliation::import_statement(firm_id, account_id, parsed_csv(), created_by, audit_user_id).await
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

async fn only_line_of(firm_id: i64, import_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm_id} AND import_id = {import_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

/// Imports a one-line statement and returns the id of its only line.
async fn imported_line(
    firm_id: i64,
    account_id: i64,
    (member, admin_id): (i64, i64),
    (txn_id, amount_cents): (&str, i64),
) -> laravel::Result<i64> {
    let imported = reconciliation::import_statement(
        firm_id,
        account_id,
        one_line_statement(txn_id, amount_cents),
        member,
        admin_id,
    )
    .await?;
    only_line_of(firm_id, imported.import_id).await
}
