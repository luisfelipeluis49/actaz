//! The budget and the accrual book recognize the same amounts (#519), paid or not.

use super::reports::lucro_presumido_client_case;
use super::{account, entry, issue_invoice, setup};
use crate::common::finance::{category, member_id};
use app::models::{Firm, User};
use app::services::{finance, finance_books, invoicing, taxes};
use laravel::db::query;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;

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
    pay_with(firm, admin, bank, title_id, [cents, 0, 0], "2027-02-20").await
}

/// Pays `[principal, late fee, discount]`.
async fn pay_with(
    firm: &Firm,
    admin: &User,
    bank: i64,
    title_id: i64,
    [principal_cents, acrescimo_cents, desconto_cents]: [i64; 3],
    paid_on: &str,
) -> laravel::Result<()> {
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id: bank,
            principal_cents,
            acrescimo_cents,
            desconto_cents,
            paid_on,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

/// Takes back the last payment of a title.
async fn undo_payment(firm: &Firm, admin: &User, title_id: i64, reversed_on: &str) -> laravel::Result<()> {
    let settlement =
        query!("SELECT max(id) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .expect("a payment");
    let member = member_id(firm.id, admin.id).await?;
    finance::undo_title_settlement(firm.id, settlement, member, admin.id, reversed_on).await?;
    Ok(())
}

/// What the budget has as actual amount of a category in a month of 2027.
async fn budgeted_in(firm_id: i64, category_id: i64, month: i16) -> laravel::Result<i64> {
    let lines = finance_books::budget_lines(firm_id, 2027).await?;
    let line = lines
        .iter()
        .find(|line| line.category_id == category_id && line.month == month);
    Ok(line.map_or(0, |line| line.actual_cents.parse().expect("cents")))
}

async fn budgeted(firm_id: i64, category_id: i64) -> laravel::Result<i64> {
    budgeted_in(firm_id, category_id, 2).await
}

/// Income minus expense of February in the accrual book.
async fn book_result(firm: &Firm, admin: &User) -> laravel::Result<i64> {
    book_result_of(firm, admin, "2027-02").await
}

async fn book_result_of(firm: &Firm, admin: &User, month: &str) -> laravel::Result<i64> {
    let report = finance_books::books_report(firm.id, admin.id, month, month).await?;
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
async fn the_budget_has_the_unpaid_bills_and_invoices_of_the_accrual_book(app: Application) -> laravel::Result<()> {
    app.travel_to("2027-03-05T15:00:00Z".parse::<Timestamp>()?);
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
    recognize_by(&firm, "competencia").await?;
    let held = category(firm.id, "sucumbencia_devida_advogado").await?;
    title(&firm, &admin, "pagar", held, 9_000).await?;
    assert_eq!(budgeted(firm.id, held).await?, 0);
    assert_eq!(book_result(&firm, &admin).await?, 0);
    Ok(())
}

/// Late fees and discounts of payments: the budget and the book hold them, in the month of the payment.
#[laravel::test]
async fn a_late_fee_and_a_discount_change_the_expense_of_the_month_of_the_payment(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    recognize_by(&firm, "competencia").await?;
    let bank = account(firm.id, &admin, "Conta dos pagamentos").await?;
    let rent = category(firm.id, "aluguel").await?;
    let software = category(firm.id, "software").await?;

    let late = title(&firm, &admin, "pagar", rent, 100_000).await?;
    pay_with(&firm, &admin, bank, late, [100_000, 5_000, 0], "2027-02-20").await?;
    assert_eq!(budgeted(firm.id, rent).await?, 105_000);
    let cheaper = title(&firm, &admin, "pagar", software, 100_000).await?;
    pay_with(&firm, &admin, bank, cheaper, [100_000, 0, 10_000], "2027-02-20").await?;
    assert_eq!(budgeted(firm.id, software).await?, 90_000);
    assert_eq!(book_result(&firm, &admin).await?, -195_000);

    undo_payment(&firm, &admin, late, "2027-02-25").await?;
    assert_eq!(budgeted(firm.id, rent).await?, 100_000, "the bill is open again");
    undo_payment(&firm, &admin, cheaper, "2027-03-02").await?;
    assert_eq!(budgeted(firm.id, software).await?, 90_000, "February stays as it was");
    assert_eq!(budgeted_in(firm.id, software, 3).await?, 10_000, "March takes it back");
    assert_eq!(book_result(&firm, &admin).await?, -190_000);
    assert_eq!(book_result_of(&firm, &admin, "2027-03").await?, -10_000);
    Ok(())
}

/// A title of February paid in two parts, in February and in March. The tax estimate stays on the price agreed.
#[laravel::test]
async fn each_part_of_a_payment_brings_its_own_late_fee(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    app.travel_to("2027-04-10T15:00:00Z".parse::<Timestamp>()?);
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm.id}")
        .update()
        .await?;
    recognize_by(&firm, "competencia").await?;
    let bank = account(firm.id, &admin, "Conta dos recebimentos").await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let fee = title(&firm, &admin, "receber", fees, 100_000).await?;
    pay_with(&firm, &admin, bank, fee, [40_000, 0, 1_000], "2027-02-20").await?;
    pay_with(&firm, &admin, bank, fee, [60_000, 3_000, 500], "2027-03-10").await?;

    assert_eq!(budgeted(firm.id, fees).await?, 99_000);
    assert_eq!(budgeted_in(firm.id, fees, 3).await?, 2_500);
    assert_eq!(book_result(&firm, &admin).await?, 99_000);
    assert_eq!(book_result_of(&firm, &admin, "2027-03").await?, 2_500);
    for (month, gross) in [(2, 100_000), (3, 0)] {
        let estimate = taxes::compute(firm.id, Date::new(2027, month, 1)?).await?;
        assert_eq!(estimate.gross_revenue_cents, gross, "month {month}");
    }
    Ok(())
}

/// By cash an entry dated after today is forecast, in the budget and in both cash books.
#[laravel::test]
async fn by_cash_an_entry_of_a_later_day_is_not_there_yet(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    // Still the 10th in São Paulo.
    app.travel_to("2027-02-11T02:00:00Z".parse::<Timestamp>()?);
    recognize_by(&firm, "caixa").await?;
    let bank = account(firm.id, &admin, "Conta do caixa").await?;
    let software = category(firm.id, "software").await?;
    for (day, cents) in [("2027-02-10", 3_000), ("2027-02-11", 7_000)] {
        let month = "2027-02-01";
        entry(
            firm.id, &admin, bank, software, "saida", day, month, cents, "Licença", None, None,
        )
        .await?;
    }
    assert_eq!(cash_of_february(&firm, &admin, software).await?, [3_000; 4]);
    app.travel_to("2027-02-11T03:00:00Z".parse::<Timestamp>()?);
    assert_eq!(cash_of_february(&firm, &admin, software).await?, [10_000; 4]);
    Ok(())
}

/// The expense in the budget, in the cash book, on the cash basis of the books, and in the book of an autônomo.
async fn cash_of_february(firm: &Firm, admin: &User, category_id: i64) -> laravel::Result<[i64; 4]> {
    let cents = |value: Option<&String>| value.map_or(0, |value| value.parse::<i64>().expect("cents"));
    let budget = budgeted(firm.id, category_id).await?;
    let books = finance_books::books_report(firm.id, admin.id, "2027-02", "2027-02").await?;
    let book = cents(books.cash_book.first().map(|row| &row.total_cents));
    let basis = cents(books.cash_basis.first().map(|row| &row.total_cents));
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao' WHERE id={firm.id}")
        .update()
        .await?;
    let own = finance_books::books_report(firm.id, admin.id, "2027-02", "2027-02").await?;
    query!("UPDATE firms SET legal_form='sociedade',tax_regime='simples_nacional' WHERE id={firm.id}")
        .update()
        .await?;
    Ok([
        budget,
        book,
        basis,
        cents(own.autonomo.first().map(|row| &row.total_cents)),
    ])
}
