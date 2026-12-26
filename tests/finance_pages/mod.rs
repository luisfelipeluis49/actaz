//! The billing-by-case page and the finance overview (#438), over one hand-worked set of books.
//!
//! Client "Empresa Alfa" (a company, firm on lucro presumido) has cases A, B and C; "Cliente Secreto" has
//! the sealed case S. One invoice bills R$ 6.000,00 of A and R$ 4.000,00 of C: IRRF R$ 150,00 and CSLL
//! R$ 100,00 leave R$ 9.750,00 receivable, of which R$ 1.000,00 is paid. One reimbursement title covers
//! R$ 100,00 of A and R$ 200,00 of B, of which R$ 150,00 is paid (the older expense first).

use crate::common::finance::{category, user};
use crate::common::members::{member, seeded_firm};
use app::models::ProfilePermission;
use app::models::{Contact, Firm, LegalCase, User};
use app::services::{case_expenses, case_fees, finance, finance_collection, invoicing, timesheets};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

mod access;
mod ageing;
mod attribution;
mod billing;
mod case_filter;
mod month;
mod overview;

const BILLING: &str = "/erp/juridico/faturamento";
const OVERVIEW: &str = "/erp/adm/financas";

struct Books {
    firm: Firm,
    admin: User,
    member: i64,
    bank: i64,
    client: i64,
    secret_client: i64,
    case_a: i64,
    case_b: i64,
    case_c: i64,
    sealed: i64,
}

/// The firm, its bank account, two clients and four cases, with no money in them yet.
async fn office() -> laravel::Result<Books> {
    let firm = seeded_firm().await?;
    let admin = user("admin").await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm.id}")
        .update()
        .await?;
    let client = client_named(firm.id, "Empresa Alfa").await?;
    query!("UPDATE contacts SET is_company=true, is_simples_nacional=false WHERE firm_id={firm.id} AND id={client}")
        .update()
        .await?;
    let secret_client = client_named(firm.id, "Cliente Secreto").await?;
    let books = Books {
        member: member(firm.id, admin.id).await?,
        bank: bank_account(firm.id, &admin).await?,
        case_a: case_of(&firm, &admin, client, "Ação Alfa João").await?,
        case_b: case_of(&firm, &admin, client, "Ação Beta").await?,
        case_c: case_of(&firm, &admin, client, "Ação Gama").await?,
        sealed: case_of(&firm, &admin, secret_client, "Ação Sigilosa Ômega").await?,
        client,
        secret_client,
        firm,
        admin,
    };
    Ok(books)
}

async fn books() -> laravel::Result<Books> {
    let books = office().await?;
    fill(&books).await?;
    Ok(books)
}

/// Fee terms, the invoice, the reimbursement, what is left to bill and a title without a case.
/// The receivables fall due in 2099, so that none turns overdue as time passes.
async fn fill(books: &Books) -> laravel::Result<()> {
    agreement(books, books.case_a, 500_000).await?;
    agreement(books, books.sealed, 987_613).await?;
    invoice(books).await?;
    reimbursement(books).await?;
    approved_hour(books, books.case_a, 35_000).await?;
    approved_hour(books, books.sealed, 70_000).await?;
    expense(books, books.case_b, "2027-02-20", 7_000).await?;
    title(
        books,
        "receber",
        80_000,
        "2099-06-30",
        Some(books.secret_client),
        Some(books.sealed),
    )
    .await?;
    title(books, "receber", 50_000, "2099-06-30", Some(books.client), None).await?;
    let mut sealed = LegalCase::find_or_fail(books.sealed).await?;
    sealed.seal(books.admin.id).await?;
    Ok(())
}

async fn invoice(books: &Books) -> laravel::Result<()> {
    let first = approved_hour(books, books.case_a, 600_000).await?;
    let second = approved_hour(books, books.case_c, 400_000).await?;
    let firm = books.firm.id;
    let draft = invoicing::create_draft(
        firm,
        books.client,
        &[first, second],
        "2027-03-01",
        false,
        None,
        None,
        books.admin.id,
    )
    .await?;
    let fees = category(firm, "honorarios_contratuais").await?;
    invoicing::emit(firm, draft, fees, "2099-03-31", "2027-03-01", books.admin.id).await?;
    let receivable = query!("SELECT receivable_title_id FROM invoices WHERE firm_id={firm} AND id={draft}")
        .scalar::<i64>()
        .await?
        .expect("invoice title");
    settle(books, receivable, 100_000, "2027-03-05").await
}

async fn reimbursement(books: &Books) -> laravel::Result<()> {
    let older = expense(books, books.case_a, "2027-02-10", 10_000).await?;
    let newer = expense(books, books.case_b, "2027-02-11", 20_000).await?;
    let id = case_expenses::request_reimbursement(
        books.firm.id,
        &[older, newer],
        "2099-04-30",
        books.member,
        books.admin.id,
    )
    .await?;
    settle(books, id, 15_000, "2027-03-06").await
}

async fn client_named(firm_id: i64, name: &str) -> laravel::Result<i64> {
    let contact =
        create!(Contact::factory() { firm_id: firm_id, contact_type: "client", status: "active", name: name }).await?;
    Ok(contact.id)
}

async fn case_of(firm: &Firm, admin: &User, client: i64, title: &str) -> laravel::Result<i64> {
    let case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(client),
        responsible_user_id: Some(admin.id),
        title: title,
    })
    .await?;
    Ok(case.id)
}

async fn bank_account(firm_id: i64, admin: &User) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: "Banco do escritório",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 1_000_000,
            opened_on: "2026-01-01",
            audit_user_id: admin.id,
        },
    )
    .await
}

async fn agreement(books: &Books, case_id: i64, cents: i64) -> laravel::Result<i64> {
    case_fees::create_agreement(
        books.firm.id,
        case_fees::NewAgreement {
            case_id,
            client_contact_id: None,
            fee_kind: "contratual_fixo",
            amount_cents: Some(cents),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: None,
            contract_reference_date: None,
            contract_filed_on: None,
            retention_clause: None,
            effective_on: "2026-01-01",
            previous_fee: case_fees::PreviousFee {
                adds: Some(false),
                replaced: &[],
            },
            membership_id: books.member,
            actor_id: books.admin.id,
        },
    )
    .await
}

/// One approved, billable hour at `rate_cents`, so the entry is worth exactly that.
async fn approved_hour(books: &Books, case_id: i64, rate_cents: i64) -> laravel::Result<i64> {
    approved_hour_on(books, case_id, rate_cents, "2027-02-01").await
}

async fn approved_hour_on(books: &Books, case_id: i64, rate_cents: i64, day: &str) -> laravel::Result<i64> {
    time_entry(books, case_id, rate_cents, day, (true, "aprovado")).await
}

/// One hour, billable or not, in the given review status. An approved entry cannot be changed afterwards.
async fn time_entry(
    books: &Books,
    case_id: i64,
    rate_cents: i64,
    day: &str,
    (billable, status): (bool, &str),
) -> laravel::Result<i64> {
    let (firm, member) = (books.firm.id, books.member);
    let description = timesheets::encrypt_description("Trabalho interno")?;
    // The rate and its band are only kept once an entry is approved.
    let approved = status == "aprovado";
    let rate = approved.then_some(rate_cents);
    let band = approved.then_some("associado_pleno");
    Ok(query!(
        "INSERT INTO time_entries (firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
         VALUES ({firm},{member},{case_id},{day}::date,60,{description},{billable},{status},{rate},{band}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("time entry"))
}

/// A reimbursable expense the office advanced, with a receipt on record.
async fn expense(books: &Books, case_id: i64, incurred_on: &str, cents: i64) -> laravel::Result<i64> {
    let firm = books.firm.id;
    let id = expense_without_receipt(books, case_id, incurred_on, cents).await?;
    let name = laravel::crypt::encrypt_string("recibo.pdf")?;
    let key = format!("case-expenses/{firm}/{id}/receipt.enc");
    let hash = "0".repeat(64);
    query!(
        "INSERT INTO case_expense_receipts(firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted)
         VALUES({firm},{id},{key},{hash},10,'application/pdf',{name},{name})"
    )
    .insert()
    .await?;
    Ok(id)
}

/// The same expense before anyone attached proof of it, so it may not be billed yet.
async fn expense_without_receipt(books: &Books, case_id: i64, incurred_on: &str, cents: i64) -> laravel::Result<i64> {
    let firm = books.firm.id;
    case_expenses::create(
        firm,
        case_expenses::NewExpense {
            legal_case_id: case_id,
            incurred_on,
            amount_cents: cents,
            category_id: category(firm, "custas_adiantadas").await?,
            description: "Custas",
            supplier: None,
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some(incurred_on),
            payment_account_id: None,
            created_by: books.member,
            audit_user_id: books.admin.id,
        },
    )
    .await
}

/// A title to create; [`bill`] fills in what most tests leave alone.
struct Bill<'a> {
    kind: &'a str,
    cents: i64,
    due_on: &'a str,
    category: &'a str,
    competence: &'a str,
    client: Option<i64>,
    case_id: Option<i64>,
}

fn bill<'a>(kind: &'a str, cents: i64, due_on: &'a str) -> Bill<'a> {
    let category = if kind == "receber" {
        "honorarios_contratuais"
    } else {
        "custas_adiantadas"
    };
    Bill {
        kind,
        cents,
        due_on,
        category,
        competence: "2026-01-01",
        client: None,
        case_id: None,
    }
}

async fn add_title(books: &Books, bill: Bill<'_>) -> laravel::Result<i64> {
    let ids = finance::create_titles(
        books.firm.id,
        finance::NewTitle {
            kind: bill.kind,
            category_id: category(books.firm.id, bill.category).await?,
            default_account_id: None,
            contact_id: bill.client,
            legal_case_id: bill.case_id,
            description: "Título de teste",
            document_number: None,
            issued_on: "2026-01-01",
            due_on: bill.due_on,
            competence_month: bill.competence,
            amount_cents: bill.cents,
            installments: 1,
            created_by: books.member,
            audit_user_id: books.admin.id,
        },
    )
    .await?;
    Ok(ids[0])
}

async fn title(
    books: &Books,
    kind: &str,
    cents: i64,
    due_on: &str,
    client: Option<i64>,
    case_id: Option<i64>,
) -> laravel::Result<i64> {
    add_title(
        books,
        Bill {
            client,
            case_id,
            ..bill(kind, cents, due_on)
        },
    )
    .await
}

/// Adds one permission to the user's profile in the firm.
async fn grant(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .expect("profile");
    let permission_id = query!("SELECT id FROM permissions WHERE key={key}")
        .scalar::<i64>()
        .await?
        .expect("permission");
    create!(ProfilePermission {
        profile_id,
        permission_id
    })
    .await?;
    Ok(())
}

/// Today in Brasília, as the pages count it.
fn today() -> laravel::Result<laravel::time::civil::Date> {
    Ok(laravel::now().in_tz("America/Sao_Paulo")?.date())
}

fn cents(value: &Value) -> i64 {
    value.as_str().expect("cents").parse().expect("cents")
}

async fn settle(books: &Books, title_id: i64, cents: i64, paid_on: &str) -> laravel::Result<()> {
    finance::settle_title(
        books.firm.id,
        title_id,
        finance::NewSettlement {
            account_id: books.bank,
            principal_cents: cents,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on,
            created_by: books.member,
            audit_user_id: books.admin.id,
        },
    )
    .await?;
    Ok(())
}

/// The props of an Inertia page the user can open.
async fn page(app: &Application, user: &User, url: &str) -> laravel::Result<Value> {
    let response = app.get(url).acting_as(user).await;
    response.assert_ok();
    response.assert_header("cache-control", "private, no-store");
    let inertia = response.assert_inertia();
    Ok(serde_json::to_value(&inertia.page().props)?)
}
