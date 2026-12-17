use app::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use app::models::{Firm, User};
use app::services::{finance, invoicing, timesheets};
use laravel::crypt::{Cipher, Encrypter};
use laravel::db::query;
use laravel::storage;
use sha2::Digest;

mod budgets;
mod exports;
mod receipts;
mod reports;
mod retention;

async fn setup() -> laravel::Result<(Firm, User, User)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    let collaborator = user("colaborador").await?;
    Ok((firm, admin, collaborator))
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

async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn account(firm_id: i64, admin: &User, name: &str) -> laravel::Result<i64> {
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
            audit_user_id: admin.id,
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn entry(
    firm_id: i64,
    admin: &User,
    account_id: i64,
    category_id: i64,
    direction: &str,
    occurred_on: &str,
    competence_month: &str,
    cents: i64,
    description: &str,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
) -> laravel::Result<i64> {
    finance::create_entry(
        firm_id,
        finance::NewEntry {
            account_id,
            category_id,
            amount_cents: cents,
            direction,
            occurred_on,
            competence_month,
            description,
            contact_id,
            legal_case_id,
            created_by: member_id(firm_id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await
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
    query!("INSERT INTO profile_permission(profile_id,permission_id) VALUES ({profile_id},{permission_id}) ON CONFLICT DO NOTHING").insert().await?;
    Ok(())
}

async fn foreign_firm(firm: &Firm, admin: &User) -> laravel::Result<(i64, i64)> {
    let other = Firm::factory().create().await?;
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!("INSERT INTO firm_user(firm_id,user_id,profile_id,active,created_at,updated_at) VALUES ({other.id},{admin.id},{profile_id},true,now(),now())").insert().await?;
    let other_member = query!("SELECT id FROM firm_user WHERE firm_id={other.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    Ok((other.id, other_member))
}

async fn approved_time_entry(firm_id: i64, admin: &User, case_id: i64, rate: i64) -> laravel::Result<i64> {
    let membership_id = member_id(firm_id, admin.id).await?;
    let encrypted = timesheets::encrypt_description("Atividade interna de teste")?;
    Ok(query!("INSERT INTO time_entries(firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
        VALUES ({firm_id},{membership_id},{case_id},'2027-02-01',60,{encrypted},true,'aprovado',{rate},'associado_pleno') RETURNING id")
        .scalar::<i64>().await?.unwrap())
}

async fn issue_invoice(
    firm_id: i64,
    admin: &User,
    client_id: i64,
    case_id: i64,
    category_id: i64,
    issued_on: &str,
    rate: i64,
) -> laravel::Result<i64> {
    let entry = approved_time_entry(firm_id, admin, case_id, rate).await?;
    let draft =
        invoicing::create_draft(firm_id, client_id, &[entry], "2027-02-01", false, None, None, admin.id).await?;
    invoicing::emit(firm_id, draft, category_id, "2027-12-31", issued_on, admin.id).await?;
    Ok(draft)
}

async fn stored_receipt(firm_id: i64, expense_id: i64, age_hours: i64) -> laravel::Result<i64> {
    let bytes = b"%PDF-1.7\nreceipt\n%%EOF";
    let token = query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .unwrap();
    let key = format!("case-expenses/{firm_id}/{expense_id}/{token}.enc");
    let data_key = Encrypter::generate_key(Cipher::Aes256Gcm);
    let encrypter = Encrypter::new(data_key.as_bytes(), Cipher::Aes256Gcm)?;
    let encrypted = encrypter.encrypt(hex::encode(bytes))?.into_bytes();
    storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?.put(&key, encrypted).await?;
    let filename = laravel::crypt::encrypt_string("receipt.pdf")?;
    let wrapped = laravel::crypt::encrypt_string(&data_key)?;
    let checksum = hex::encode(sha2::Sha256::digest(bytes));
    let size_bytes = bytes.len() as i64;
    Ok(query!("INSERT INTO case_expense_receipts(firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted,created_at)
        VALUES ({firm_id},{expense_id},{key},{checksum},{size_bytes},'application/pdf',{filename},{wrapped},now()-({age_hours} * interval '1 hour')) RETURNING id")
        .scalar::<i64>().await?.unwrap())
}
