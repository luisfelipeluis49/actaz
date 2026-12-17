use app::models::{Firm, ProfilePermission, User};
use app::services::finance;
use laravel::db::query;
use laravel::model::create;

mod pages;
mod privacy;
mod rules;
mod settlement;

const OLD_KEY: &str = "fin-prev-key-1234567890123456789";

const TITLES: &str = "/erp/financeiro/titulos";

async fn setup() -> laravel::Result<(Firm, User, User)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    let supervised = user("supervisionado").await?;
    Ok((firm, admin, supervised))
}

async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn member(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn account(firm_id: i64, actor: &User, label: &str) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: label,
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

#[allow(clippy::too_many_arguments)]
async fn title(
    firm_id: i64,
    actor: &User,
    kind: &str,
    category_id: i64,
    amount: i64,
    due: &str,
    installments: u8,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
) -> laravel::Result<Vec<i64>> {
    finance::create_titles(
        firm_id,
        finance::NewTitle {
            kind,
            category_id,
            default_account_id: None,
            contact_id,
            legal_case_id,
            description: "Título de teste",
            document_number: Some("DOC-47"),
            issued_on: "2027-01-01",
            due_on: due,
            competence_month: "2027-01-01",
            amount_cents: amount,
            installments,
            created_by: member(firm_id, actor.id).await?,
            audit_user_id: actor.id,
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn settle(
    firm_id: i64,
    title_id: i64,
    actor: &User,
    account_id: i64,
    principal: i64,
    extra: i64,
    discount: i64,
    paid_on: &str,
) -> laravel::Result<i64> {
    finance::settle_title(
        firm_id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: principal,
            acrescimo_cents: extra,
            desconto_cents: discount,
            paid_on,
            created_by: member(firm_id, actor.id).await?,
            audit_user_id: actor.id,
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn ledger_entry(
    firm_id: i64,
    actor: &User,
    account_id: i64,
    category_id: i64,
    amount: i64,
    direction: &str,
    occurred_on: &str,
    competence_month: &str,
) -> laravel::Result<i64> {
    finance::create_entry(
        firm_id,
        finance::NewEntry {
            account_id,
            category_id,
            amount_cents: amount,
            direction,
            occurred_on,
            competence_month,
            description: "Lançamento de teste",
            contact_id: None,
            legal_case_id: None,
            created_by: member(firm_id, actor.id).await?,
            audit_user_id: actor.id,
        },
    )
    .await
}

async fn grant_finance(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    let profile = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    for key in ["finance.view", "finance.manage"] {
        let permission = query!("SELECT id FROM permissions WHERE key={key}")
            .scalar::<i64>()
            .await?
            .unwrap();
        if !query!(
            "SELECT EXISTS(SELECT 1 FROM profile_permission WHERE profile_id={profile} AND permission_id={permission})"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false)
        {
            create!(ProfilePermission {
                profile_id: profile,
                permission_id: permission
            })
            .await?;
        }
    }
    Ok(())
}
