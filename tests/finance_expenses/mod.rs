use app::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use app::models::{Contact, Firm, LegalCase, User};
use app::services::{case_expenses, finance};
use laravel::crypt::{Cipher, Encrypter};
use laravel::db::query;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use sha2::Digest;

mod access;
mod batches;
mod lifecycle;
mod opponent;
mod receipts;
mod settlement;

const OLD_KEY: &str = "fin-prev-key-1234567890123456789";

fn previous_key_app() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

async fn setup() -> laravel::Result<(Firm, User, User, LegalCase, i64, i64)> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    let supervised = user("supervisionado").await?;
    let client = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        name: "Cliente de teste",
    })
    .await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(client.id),
        title: "Caso de despesas",
    })
    .await?;
    let admin_member = member(firm.id, admin.id).await?;
    Ok((firm, admin, supervised, legal_case, admin_member, client.id))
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

async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn account(firm_id: i64, admin: &User) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta de despesas",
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

async fn expense(
    firm_id: i64,
    admin: &User,
    case_id: i64,
    category_id: i64,
    funding: &str,
    reimbursable: bool,
) -> laravel::Result<i64> {
    case_expenses::create(
        firm_id,
        case_expenses::NewExpense {
            legal_case_id: case_id,
            incurred_on: "2027-04-10",
            amount_cents: 12_345,
            category_id,
            description: "Custas de diligência",
            supplier: Some("Cartório"),
            reimbursable,
            funding_state: funding,
            paid_on: (funding != "paga_pelo_cliente").then_some("2027-04-10"),
            payment_account_id: None,
            created_by: member(firm_id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await
}

async fn add_receipt(firm_id: i64, expense_id: i64) -> laravel::Result<i64> {
    let bytes = b"%PDF-1.7\nfixture\n%%EOF";
    let token = query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .unwrap();
    let key = format!("case-expenses/{firm_id}/{expense_id}/{token}.enc");
    let data_key = Encrypter::generate_key(Cipher::Aes256Gcm);
    let data_encrypter = Encrypter::new(data_key.as_bytes(), Cipher::Aes256Gcm)?;
    let ciphertext = data_encrypter.encrypt(hex::encode(bytes))?.into_bytes();
    storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?.put(&key, ciphertext).await?;
    let name = laravel::crypt::encrypt_string("nota fiscal.pdf")?;
    let encrypted_data_key = laravel::crypt::encrypt_string(&data_key)?;
    let checksum = hex::encode(sha2::Sha256::digest(bytes));
    let size = bytes.len() as i64;
    Ok(query!("INSERT INTO case_expense_receipts (firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted) VALUES ({firm_id},{expense_id},{key},{checksum},{size},'application/pdf',{name},{encrypted_data_key}) RETURNING id")
        .insert_returning_id().await?.unwrap())
}
