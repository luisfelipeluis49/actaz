//! The budget and the accrual book recognize the same amounts (#519), paid or not.

use super::reports::lucro_presumido_client_case;
use super::{account, entry, issue_invoice, setup};
use crate::common::finance::{category, member_id};
use app::models::{Firm, User};
use app::services::{finance, finance_books, invoicing};
use laravel::db::query;
use laravel::testing::prelude::*;

/// A title of February, returning its id.
async fn title(firm: &Firm, admin: &User, kind: &str, category_id: i64, cents: i64) -> laravel::Result<i64> {
    let ids = finance::create_titles(
        firm.id,
        finance::NewTitle {
            kind,
            category_id,
            default_account_id: None,
            contact_id: None,
            legal_case_id: None,
            description: "Título de fevereiro",
            document_number: None,
            issued_on: "2027-02-12",
            due_on: "2027-03-01",
            competence_month: "2027-02-01",
            amount_cents: cents,
            installments: 1,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(ids[0])
}

async fn pay(firm: &Firm, admin: &User, bank: i64, title_id: i64, cents: i64) -> laravel::Result<()> {
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id: bank,
            principal_cents: cents,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-02-20",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

/// What the budget has as actual amount of a category in February.
async fn budgeted(firm_id: i64, category_id: i64) -> laravel::Result<i64> {
    let lines = finance_books::budget_lines(firm_id, 2027).await?;
    let line = lines
        .iter()
        .find(|line| line.category_id == category_id && line.month == 2);
    Ok(line.map_or(0, |line| line.actual_cents.parse().expect("cents")))
}

/// Income minus expense of February in the accrual book.
async fn book_result(firm: &Firm, admin: &User) -> laravel::Result<i64> {
    let report = finance_books::books_report(firm.id, admin.id, "2027-02", "2027-02").await?;
    let cents = |direction: &str| {
        let row = report.accrual_basis.iter().find(|row| row.direction == direction);
        row.map_or(0, |row| row.total_cents.parse::<i64>().expect("cents"))
    };
    Ok(cents("entrada") - cents("saida"))
}

async fn recognize_by(firm: &Firm, basis: &str) -> laravel::Result<()> {
    query!("UPDATE firms SET revenue_recognition={basis} WHERE id={firm.id}")
        .update()
        .await?;
    Ok(())
}

/// Bills of February: one unpaid with a plain entry in the same category, and one paid in part.
async fn seed_expenses(firm: &Firm, admin: &User, software: i64, rent: i64) -> laravel::Result<()> {
    let bank = account(firm.id, admin, "Conta do orçamento").await?;
    title(firm, admin, "pagar", software, 30_000).await?;
    let half_paid = title(firm, admin, "pagar", rent, 80_000).await?;
    pay(firm, admin, bank, half_paid, 20_000).await?;
    let (day, month) = ("2027-02-15", "2027-02-01");
    entry(
        firm.id, admin, bank, software, "saida", day, month, 5_000, "Licença", None, None,
    )
    .await?;
    Ok(())
}

#[laravel::test]
async fn the_budget_has_the_unpaid_bills_and_invoices_of_the_accrual_book(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let (client, case) = lucro_presumido_client_case(&firm, "Cliente do orçamento", "Orçamento").await?;
    recognize_by(&firm, "competencia").await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let software = category(firm.id, "software").await?;
    let rent = category(firm.id, "aluguel").await?;
    issue_invoice(firm.id, &admin, client, case, fees, "2027-02-10", 1_000_000).await?;
    let cancelled = issue_invoice(firm.id, &admin, client, case, fees, "2027-02-11", 300_000).await?;
    invoicing::cancel(firm.id, cancelled, "Cancelada em teste", admin.id).await?;
    seed_expenses(&firm, &admin, software, rent).await?;

    let gross = "the gross fee, with what the client withholds";
    assert_eq!(budgeted(firm.id, fees).await?, 1_000_000, "{gross}");
    assert_eq!(
        budgeted(firm.id, software).await?,
        35_000,
        "the unpaid bill and the entry"
    );
    assert_eq!(budgeted(firm.id, rent).await?, 80_000, "the whole bill, once");
    assert_eq!(book_result(&firm, &admin).await?, 1_000_000 - 35_000 - 80_000);

    recognize_by(&firm, "caixa").await?;
    assert_eq!(budgeted(firm.id, fees).await?, 0);
    assert_eq!(budgeted(firm.id, rent).await?, 20_000, "by cash only what was paid");
    Ok(())
}

/// A bill that hands over money of others is neither income nor expense of the firm, in the book or in the budget.
#[laravel::test]
async fn titles_of_clients_money_stay_out_of_the_book_and_the_budget(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido',revenue_recognition='competencia' WHERE id={firm.id}")
        .update()
        .await?;
    let held = category(firm.id, "valores_terceiros").await?;
    let member = member_id(firm.id, admin.id).await?;
    let description = laravel::crypt::encrypt_string("Repasse")?;
    query!(
        "INSERT INTO finance_titles(firm_id,kind,category_id,description,issued_on,due_on,competence_month,amount_cents,created_by)
         VALUES({firm.id},'pagar',{held},{description},'2027-02-12','2027-03-01','2027-02-01',9000,{member})"
    )
    .insert()
    .await?;
    assert_eq!(budgeted(firm.id, held).await?, 0);
    assert_eq!(book_result(&firm, &admin).await?, 0);
    Ok(())
}
