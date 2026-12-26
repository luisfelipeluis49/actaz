use crate::common::members::member;
use app::models::{Contact, Firm, LegalCase, ProfilePermission, User};
use app::services::{
    case_expenses, case_fees, client_funds, crm_retention, finance, finance_collection, invoicing, payments,
};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, civil::Date};
use serde_json::json;

mod access;
mod access_foreign;
mod authorization;
mod deadlines;
mod expenses;
mod expenses_invoice;
mod fee_retention;
mod fee_retention_cases;
mod fees_in_force;
mod reversals;
mod rotation;
mod undone_refunds;
mod unreadable;

const PATH: &str = "/erp/financeiro/valores-de-terceiros";

const OLD_KEY: &str = "0123456789abcdef0123456789abcdef";

struct Ctx<'a> {
    firm_id: i64,
    admin: &'a User,
    member_id: i64,
    contact: i64,
    holding: i64,
    office: i64,
    destination: i64,
}

impl Ctx<'_> {
    async fn fund(&self, case_id: Option<i64>, cleared_on: &str, amount: i64) -> laravel::Result<i64> {
        receipt(
            self.firm_id,
            self.admin,
            self.member_id,
            self.contact,
            self.holding,
            case_id,
            cleared_on,
            amount,
        )
        .await
    }
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

async fn setup() -> laravel::Result<(Firm, User, i64)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    Ok((firm.clone(), admin.clone(), member(firm.id, admin.id).await?))
}

async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn client(firm_id: i64, name: &str) -> laravel::Result<i64> {
    Ok(create!(Contact::factory() { firm_id, contact_type: "client", name })
        .await?
        .id)
}

async fn account(firm_id: i64, admin: &User, kind: &str, name: &str) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind,
            name,
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id: admin.id,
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
async fn receipt(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact_id: i64,
    account_id: i64,
    case_id: Option<i64>,
    cleared_on: &str,
    amount: i64,
) -> laravel::Result<i64> {
    client_funds::create_receipt(
        firm_id,
        client_funds::NewReceipt {
            contact_id,
            legal_case_id: case_id,
            origin: "levantamento",
            gross_cents: amount,
            cleared_on,
            description: "Crédito de valores do cliente",
            account_id,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await
}

async fn reimbursable_expense_with_receipt(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    legal_case_id: i64,
    amount_cents: i64,
) -> laravel::Result<i64> {
    let expense_id = case_expenses::create(
        firm_id,
        case_expenses::NewExpense {
            legal_case_id,
            incurred_on: "2027-05-01",
            amount_cents,
            category_id: category(firm_id, "custas_adiantadas").await?,
            description: "Despesa reembolsável com comprovante",
            supplier: None,
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-01"),
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let storage_key = format!("test/client-fund-invoice/{expense_id}/receipt.enc");
    let encrypted_name = laravel::crypt::encrypt_string("recibo-custas.pdf")?;
    let encrypted_key = laravel::crypt::encrypt_string("test-data-key")?;
    query!("INSERT INTO case_expense_receipts(firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted)
        VALUES({firm_id},{expense_id},{storage_key},repeat('c',64),1,'application/pdf',{encrypted_name},{encrypted_key})")
        .insert().await?;
    Ok(expense_id)
}

async fn invoice_fee_title(
    firm_id: i64,
    client_id: i64,
    case_id: i64,
    member_id: i64,
    admin_id: i64,
) -> laravel::Result<(i64, i64)> {
    let description = laravel::crypt::encrypt_string("Nota interna de faturamento")?;
    let entry_id = query!("INSERT INTO time_entries(firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
        VALUES({firm_id},{member_id},{case_id},'2027-05-01',60,{description},true,'aprovado',5_000,'associado_pleno') RETURNING id")
        .scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))?;
    let invoice_id = invoicing::create_draft(
        firm_id,
        client_id,
        &[entry_id],
        "2027-05-01",
        false,
        None,
        None,
        admin_id,
    )
    .await?;
    let category_id = category(firm_id, "honorarios_contratuais").await?;
    invoicing::emit(firm_id, invoice_id, category_id, "2027-06-01", "2027-05-05", admin_id).await?;
    let title_id = query!("SELECT receivable_title_id FROM invoices WHERE firm_id={firm_id} AND id={invoice_id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    Ok((invoice_id, title_id))
}

async fn connect_test_payment_provider(
    firm_id: i64,
    account_id: i64,
    member_id: i64,
    admin_id: i64,
    contact_id: i64,
) -> laravel::Result<()> {
    payments::create_connection(
        firm_id,
        "asaas",
        "sandbox",
        payments::Credentials {
            api_key: "client-fund-test-key-not-a-real-secret".into(),
            environment: "sandbox".into(),
        },
        account_id,
        member_id,
        admin_id,
    )
    .await?;
    payments::save_payer_document(firm_id, contact_id, "cpf", "529.982.247-25", member_id, admin_id).await
}

async fn grant(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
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
    Ok(())
}

fn date(value: &str) -> Date {
    value.parse().expect("test date is valid")
}
