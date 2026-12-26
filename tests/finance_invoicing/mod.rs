use app::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use app::jobs::SweepCollectionReminders;
use app::models::{Contact, Firm, LegalCase, User};
use app::services::{case_expenses, finance, invoicing, nfse, timesheets};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use sha2::Digest;

const OLD_KEY: &str = "0123456789abcdef0123456789abcdef";

async fn setup() -> laravel::Result<(Firm, User, Contact, LegalCase)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let client = create!(Contact::factory() { firm_id: firm.id, contact_type: "client", status: "active", name: "Cliente Fatura" }).await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(client.id), responsible_user_id: Some(admin.id) }).await?;
    Ok((firm, admin, client, case))
}

async fn grant_finance_permission(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let permission_id = query!("SELECT id FROM permissions WHERE key={key}")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!("INSERT INTO profile_permission (profile_id,permission_id) VALUES ({profile_id},{permission_id}) ON CONFLICT DO NOTHING")
        .insert().await?;
    Ok(())
}

async fn approved_entry(firm_id: i64, admin_id: i64, case_id: i64, amount_cents: i64) -> laravel::Result<i64> {
    approved_entry_with_snapshot(firm_id, admin_id, case_id, amount_cents, "associado_pleno", true).await
}

async fn approved_entry_with_snapshot(
    firm_id: i64,
    admin_id: i64,
    case_id: i64,
    rate_cents: i64,
    band_code: &str,
    billable: bool,
) -> laravel::Result<i64> {
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={admin_id}")
        .scalar::<i64>()
        .await?
        .expect("seeded firm membership");
    let description = timesheets::encrypt_description("Nota interna não incluída na fatura")?;
    // A day has 24 hours for one person.
    Ok(query!("INSERT INTO time_entries (firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
        VALUES ({firm_id},{member_id},{case_id},
          '2027-02-01'::date+(SELECT count(*)/24 FROM time_entries WHERE firm_id={firm_id} AND membership_id={member_id})::int,60,{description},{billable},'aprovado',{rate_cents},{band_code}) RETURNING id")
        .scalar::<i64>().await?.expect("time entry inserted"))
}

async fn reimbursable_expense(firm_id: i64, admin_id: i64, case_id: i64, amount_cents: i64) -> laravel::Result<i64> {
    let category_id = query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code='custas_adiantadas'")
        .scalar::<i64>()
        .await?
        .expect("seeded expense category");
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={admin_id}")
        .scalar::<i64>()
        .await?
        .expect("seeded firm membership");
    case_expenses::create(
        firm_id,
        case_expenses::NewExpense {
            legal_case_id: case_id,
            incurred_on: "2027-02-10",
            amount_cents,
            category_id,
            description: "Custas do processo sigiloso",
            supplier: Some("Fornecedor confidencial"),
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-02-10"),
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin_id,
        },
    )
    .await
}

async fn add_expense_receipt(firm_id: i64, expense_id: i64) -> laravel::Result<i64> {
    let bytes = b"%PDF-1.7\nfixture\n%%EOF";
    let token = query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .unwrap();
    let storage_key = format!("case-expenses/{firm_id}/{expense_id}/{token}.enc");
    let data_key = Encrypter::generate_key(Cipher::Aes256Gcm);
    let encrypted = Encrypter::new(data_key.as_bytes(), Cipher::Aes256Gcm)?
        .encrypt(hex::encode(bytes))?
        .into_bytes();
    storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?
        .put(&storage_key, encrypted)
        .await?;
    let original_name = laravel::crypt::encrypt_string("recibo.pdf")?;
    let data_key_encrypted = laravel::crypt::encrypt_string(&data_key)?;
    let sha256 = hex::encode(sha2::Sha256::digest(bytes));
    let size = bytes.len() as i64;
    Ok(query!("INSERT INTO case_expense_receipts(firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted)
        VALUES({firm_id},{expense_id},{storage_key},{sha256},{size},'application/pdf',{original_name},{data_key_encrypted}) RETURNING id")
        .insert_returning_id().await?.unwrap())
}

async fn bank_account(firm_id: i64, admin_id: i64) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta para teste de reembolso",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id: admin_id,
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn issue_invoice(
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
    case_id: i64,
    category_id: i64,
    competence_month: &str,
    issued_on: &str,
    amount_cents: i64,
) -> laravel::Result<(i64, String)> {
    let entry = approved_entry(firm_id, admin_id, case_id, amount_cents).await?;
    let draft = invoicing::create_draft(
        firm_id,
        client_id,
        &[entry],
        competence_month,
        false,
        None,
        None,
        admin_id,
    )
    .await?;
    let due_on = format!("{}-12-31", issued_on.get(0..4).unwrap_or("2027"));
    let number = invoicing::emit(firm_id, draft, category_id, &due_on, issued_on, admin_id).await?;
    Ok((draft, number))
}

async fn title_id_for_number(firm_id: i64, number: &str) -> laravel::Result<i64> {
    query!("SELECT receivable_title_id FROM invoices WHERE firm_id={firm_id} AND invoice_number={number}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

mod agreed_fee_changes;
mod agreed_fee_corrections;
mod agreed_fee_events;
mod agreed_fee_guards;
mod agreed_fee_masking;
mod agreed_fee_statements;
mod agreed_fee_versions;
mod agreed_fees;
mod agreed_fees_rules;
mod blocked;
mod client_document;
mod client_portal;
mod client_portal_guards;
mod client_view;
mod contributions;
mod expense_differences;
mod expense_emission;
mod expense_refunds_again;
mod expense_reservations;
mod guards;
mod lead_to_client;
mod letterhead;
mod lifecycle;
mod linked_titles;
mod listing;
mod public_body;
mod queue_and_numbering;
mod replaced_fees;
mod simples_guards;
mod snapshots_and_nsfe;
mod typed_withholding;
mod typed_withholding_kind;
mod unreadable;
