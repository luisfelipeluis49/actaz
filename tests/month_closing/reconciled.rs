//! The bank statement of a closed month: what is reconciled can still be corrected in the open month, and money that was
//! booked later is found again instead of being booked twice.

use super::records::{case_of_a_client, costs};
use super::refusals::statement_line;
use super::{Office, assert_closed, office};
use app::services::{bank_reconciliation, case_expenses, client_funds, finance, month_closing};
use laravel::db::{self, query};
use laravel::testing::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::InvalidInput;

const DAY: &str = "2027-06-15";
const JUNE: &str = "2027-06-01";
const NOW: &str = "2027-10-05";

async fn reconcile(office: &Office, line: i64, entry: i64) -> laravel::Result<()> {
    bank_reconciliation::confirm_match(office.firm.id, line, entry, office.member, office.admin.id).await
}

/// The reversal of `entry` with its day and the month it corrects, and whether the line is still reconciled with it.
async fn reversal_of(office: &Office, entry: i64) -> laravel::Result<(String, Option<String>, bool)> {
    let firm = office.firm.id;
    let row = query!(
        "SELECT r.occurred_on::text,r.corrects_month::text,
            EXISTS(SELECT 1 FROM bank_reconciliation_matches m JOIN bank_statement_lines l ON l.firm_id=m.firm_id AND l.id=m.line_id
                WHERE m.firm_id={firm} AND m.entry_id={entry} AND m.unmatched_at IS NULL AND l.status='conciliado')
         FROM finance_entries r WHERE r.firm_id={firm} AND r.reverses_entry_id={entry}"
    )
    .select_one_as::<(String, Option<String>, bool)>()
    .await?;
    Ok(row.expect("the reversal"))
}

fn in_october(day: &str) -> (String, Option<String>, bool) {
    (day.to_owned(), Some(JUNE.to_owned()), true)
}

/// The field at which the form says no.
fn refused_field<T: std::fmt::Debug>(result: laravel::Result<T>) -> String {
    let error = result.expect_err("a refusal");
    let invalid = error
        .downcast_ref::<InvalidInput>()
        .unwrap_or_else(|| panic!("not an answer for a person: {error}"));
    invalid.errors().keys().cloned().collect::<Vec<_>>().join(",")
}

async fn entry_of(sql_result: laravel::Result<Option<i64>>) -> laravel::Result<i64> {
    Ok(sql_result?.expect("the entry"))
}

#[laravel::test]
async fn a_reconciled_entry_of_a_closed_month_can_be_reversed(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);
    let rent = office.rent(5_000, DAY, JUNE).await?;
    let raw = office.rent(6_000, DAY, JUNE).await?;
    reconcile(&office, statement_line(&office, "a", -5_000).await?, rent).await?;
    reconcile(&office, statement_line(&office, "b", -6_000).await?, raw).await?;
    let open = finance::reverse_entry(firm, rent, "Erro", member, admin, NOW).await;
    assert_eq!(
        refused_field(open),
        "reason",
        "while June is open the match is undone first"
    );
    let written = db::transaction(async |_| reverse_by_sql(&office, raw).await).await;
    assert!(written.is_err(), "the database says the same");

    office.close_june().await?;
    let june = office.books("2027-06").await?;
    finance::reverse_entry(firm, rent, "Erro", member, admin, NOW).await?;
    assert_eq!(reversal_of(&office, rent).await?, in_october(NOW));
    reverse_by_sql(&office, raw).await?;
    assert_eq!(office.books("2027-06").await?, june);
    Ok(())
}

async fn reverse_by_sql(office: &Office, entry: i64) -> laravel::Result<()> {
    let firm = office.firm.id;
    let reason = laravel::crypt::encrypt_string("Erro")?;
    query!("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,
            description,created_by,reverses_entry_id,reversal_reason_encrypted,corrects_month)
        SELECT firm_id,account_id,category_id,amount_cents,'entrada','2027-10-05','2027-10-01',
            description,created_by,id,{reason},closed_month_of_entry(firm_id,id)
        FROM finance_entries WHERE firm_id={firm} AND id={entry}")
    .insert()
    .await?;
    Ok(())
}

#[laravel::test]
async fn a_reconciled_payment_of_a_closed_month_can_be_undone(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);
    let bill = office.title("pagar", 40_000, JUNE).await?;
    let settlement = office.pay(bill, 40_000, 0, DAY).await?;
    let entry = query!("SELECT entry_id FROM finance_title_settlements WHERE id={settlement}").scalar::<i64>();
    let entry = entry_of(entry.await).await?;
    reconcile(&office, statement_line(&office, "a", -40_000).await?, entry).await?;
    let open = finance::undo_title_settlement(firm, settlement, member, admin, NOW).await;
    assert_eq!(refused_field(open), "settlement_id");

    office.close_june().await?;
    finance::undo_title_settlement(firm, settlement, member, admin, NOW).await?;
    assert_eq!(reversal_of(&office, entry).await?, in_october(NOW));
    Ok(())
}

#[laravel::test]
async fn reconciled_costs_and_client_money_of_a_closed_month_can_be_corrected(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);
    let (case, client) = case_of_a_client(&office).await?;
    let expense = case_expenses::create(firm, costs(&office, case, 9_000, DAY).await?).await?;
    let paid = query!("SELECT entry_id FROM case_expense_payment_links WHERE expense_id={expense}").scalar::<i64>();
    let paid = entry_of(paid.await).await?;
    let received = client_funds::NewReceipt {
        contact_id: client,
        legal_case_id: None,
        origin: "acordo",
        gross_cents: 80_000,
        cleared_on: DAY,
        description: "Acordo",
        account_id: office.bank,
        created_by: member,
        audit_user_id: admin,
    };
    let receipt = client_funds::create_receipt(firm, received).await?;
    let held = query!("SELECT entry_id FROM client_fund_receipts WHERE id={receipt}").scalar::<i64>();
    let held = entry_of(held.await).await?;
    reconcile(&office, statement_line(&office, "a", -9_000).await?, paid).await?;
    reconcile(&office, statement_line(&office, "b", 80_000).await?, held).await?;
    office.close_june().await?;

    case_expenses::cancel(firm, expense, "Lançada em dobro", member, admin).await?;
    assert_eq!(reversal_of(&office, paid).await?, in_october("2027-10-10"));
    let reversal = client_funds::NewReversal {
        reversed_on: NOW,
        reason: "Conta errada",
        created_by: member,
        audit_user_id: admin,
    };
    client_funds::reverse_receipt(firm, receipt, reversal).await?;
    assert_eq!(reversal_of(&office, held).await?, in_october(NOW));
    Ok(())
}

async fn suggested(office: &Office) -> laravel::Result<Vec<i64>> {
    let lines = bank_reconciliation::statement_lines(office.firm.id, office.bank, "pendente").await?;
    let [line] = lines.as_slice() else {
        panic!("one pending line: {lines:?}");
    };
    Ok(line.suggestions.iter().map(|suggestion| suggestion.entry_id).collect())
}

/// A bill of June that was paid in June and typed in October: the line of June must not become a second entry.
#[laravel::test]
async fn a_line_of_a_closed_month_finds_the_money_that_was_booked_later(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);
    let line = statement_line(&office, "a", -40_000).await?;
    let july = office.rent(40_000, "2027-07-15", "2027-07-01").await?;
    let forecast = office.rent(40_000, "2027-11-15", "2027-11-01").await?;
    let taken_back = office.rent(40_000, "2027-08-15", "2027-08-01").await?;
    finance::reverse_entry(firm, taken_back, "Erro", member, admin, NOW).await?;
    assert!(
        suggested(&office).await?.is_empty(),
        "an open month is matched by its days"
    );

    office.close_june().await?;
    let correction = office.rent_with(40_000, NOW, "2027-10-01", Some(JUNE)).await?;
    let found = suggested(&office).await?;
    assert_eq!(
        found,
        [correction, july],
        "what names June first, and never the forecast {forecast}"
    );

    // A wrong press can be taken back: the entry of an open month moves no figure of June.
    reconcile(&office, line, july).await?;
    bank_reconciliation::unmatch(firm, line, member, admin).await?;
    reconcile(&office, line, correction).await?;
    assert_eq!(office.books("2027-06").await?.1, "0");
    Ok(())
}

/// A correction of May that is itself in June is a figure of June: once June is closed, its match stays like the others.
#[laravel::test]
async fn a_match_with_a_correction_inside_the_closed_month_stays(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);
    let may = Date::new(2027, 5, 1).expect("a date");
    let review = month_closing::review(firm, may).await?;
    month_closing::close(firm, admin, may, &review.digest).await?;
    let correction = office.rent_with(5_000, DAY, JUNE, Some("2027-05-01")).await?;
    let line = statement_line(&office, "a", -5_000).await?;
    reconcile(&office, line, correction).await?;
    office.close_june().await?;

    let undone = bank_reconciliation::unmatch(firm, line, member, admin).await;
    assert_closed("undoing the match", "line_id", undone);
    let written = db::transaction(async |_| {
        query!("UPDATE bank_reconciliation_matches SET unmatched_at=now(),unmatched_by={member} WHERE firm_id={firm} AND line_id={line}")
            .update()
            .await
    })
    .await;
    let said = written.expect_err("the database says the same").to_string();
    assert!(said.contains("closed"), "{said}");
    Ok(())
}
