use super::{assert_closed, office, status_of};
use app::models::Firm;
use app::services::{bank_reconciliation, finance, finance_books};
use laravel::db::query;
use laravel::testing::prelude::*;

const JUNE: &str = "2027-06-01";
const NOW: &str = "2027-10-05";
const OCTOBER: &str = "2027-10-01";

async fn corrected_by(firm_id: i64, entry: i64) -> laravel::Result<(String, Option<String>)> {
    let row = query!(
        "SELECT competence_month::text,corrects_month::text FROM finance_entries WHERE firm_id={firm_id} AND id={entry}"
    )
    .select_one_as::<(String, Option<String>)>()
    .await?;
    Ok(row.expect("the entry"))
}

fn corrects_june() -> (String, Option<String>) {
    (OCTOBER.to_owned(), Some(JUNE.to_owned()))
}

#[laravel::test]
async fn a_late_correction_counts_in_the_open_month_and_names_the_closed_one(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);
    let wrong = office.rent(5_000, "2027-06-15", JUNE).await?;
    let bill = office.title("pagar", 40_000, JUNE).await?;
    let settlement = office.pay(bill, 40_000, 1_000, "2027-06-20").await?;
    office.close_june().await?;
    let june = office.books("2027-06").await?;
    assert_eq!(june.1, "46000");

    let typed = office.rent_with(700, NOW, OCTOBER, Some(JUNE)).await?;
    assert_eq!(corrected_by(firm, typed).await?, corrects_june());
    let reversal = finance::reverse_entry(firm, wrong, "Erro", member, admin, NOW).await?;
    assert_eq!(corrected_by(firm, reversal).await?, corrects_june());
    let undone = finance::undo_title_settlement(firm, settlement, member, admin, NOW).await?;
    assert_eq!(corrected_by(firm, undone).await?, corrects_june());

    assert_eq!(office.books("2027-06").await?, june, "June stays as it was closed");
    // Money that comes back is "entrada" in the books, so the result says what the three corrections add up to.
    let october = finance_books::month_result(firm, "2027-10").await?;
    assert_eq!(october.result_cents, (5_000 + 1_000 - 700).to_string());
    let listed = finance::entries(firm).await?;
    let shown = listed.iter().find(|entry| entry.id == typed).expect("the entry");
    assert_eq!(shown.corrects_month.as_deref(), Some(JUNE));
    Ok(())
}

#[laravel::test]
async fn only_a_closed_month_can_be_corrected(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let open = office.rent_with(700, NOW, OCTOBER, Some(JUNE)).await;
    assert_eq!(status_of(open), 422);
    Ok(())
}

/// A June bill can be paid in October: the payment belongs to October, the expense stays in June.
#[laravel::test]
async fn a_title_of_a_closed_month_can_still_be_paid(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let bill = office.title("pagar", 40_000, JUNE).await?;
    office.close_june().await?;
    let june = office.books("2027-06").await?;
    office.pay(bill, 40_000, 2_000, NOW).await?;
    assert_eq!(office.books("2027-06").await?, june);
    assert_eq!(office.books("2027-10").await?.1, "2000", "the late fee");
    Ok(())
}

/// What ActaZ books from another record goes to the open month instead of failing.
#[laravel::test]
async fn an_entry_made_from_a_line_of_the_statement_goes_to_the_open_month(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);
    let line = super::refusals::statement_line(&office, "tarifa", -2_590).await?;
    office.close_june().await?;
    let answer = bank_reconciliation::LineCategory {
        id: crate::common::finance::category(firm, "aluguel").await?,
        income_refund: false,
    };
    let entry = bank_reconciliation::create_from_line(firm, line, answer, member, admin).await?;
    assert_eq!(corrected_by(firm, entry).await?, corrects_june());
    // A wrong correction can be taken back.
    bank_reconciliation::unmatch(firm, line, member, admin).await?;
    finance::reverse_entry(firm, entry, "Categoria errada", member, admin, NOW).await?;
    Ok(())
}

#[laravel::test]
async fn a_closing_of_one_firm_leaves_the_others_alone(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let other = Firm::factory().create().await?;
    let admin = office.admin.id;
    query!(
        "INSERT INTO finance_month_closures(firm_id,month,recognition,income_cents,expense_cents,closed_by_user_id)
         VALUES({other.id},'2027-06-01','caixa',0,0,{admin})"
    )
    .insert()
    .await?;
    office.rent(100, "2027-06-15", JUNE).await?;
    assert!(finance::closed_months(office.firm.id).await?.is_empty());
    office.close_june().await?;
    query!("UPDATE finance_month_closures SET reopened_at=now(),reopen_reason_encrypted='x' WHERE firm_id={other.id}")
        .update()
        .await?;
    assert_closed("ours", "occurred_on", office.rent(100, "2027-06-15", JUNE).await);
    Ok(())
}
