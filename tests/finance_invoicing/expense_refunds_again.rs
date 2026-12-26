//! The other party pays, or pays again, after a refund was undone and left a difference (#519, ADR 0099).
use super::expense_differences::{Costs, owed};
use super::*;
use crate::common::finance::category;

/// The other party can pay what the client was not asked for, and no more: the receivable of the difference stands.
#[laravel::test]
async fn the_other_party_does_not_pay_a_billed_difference_to_the_firm_again(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    let invoice = c.undone_after_the_issue().await?;
    let title = c.bill(3_000).await?;
    invoicing::cancel(c.s.firm.id, invoice, "Fatura errada", c.s.admin.id).await?;
    // The client would go on owing what the other party pays here.
    let refused = format!("{:?}", c.refund(8_000).await.expect_err("the receivable is open"));
    assert!(refused.contains("O cliente tem uma conta em aberto"), "{refused}");
    c.pay(title, 1_000).await?;
    assert!(c.refund(8_000).await.is_err(), "paid in part");
    c.pay(title, 2_000).await?;
    c.refund(8_000).await?;
    assert_eq!(c.splits().await?.last(), Some(&(5_000, 3_000)));
    assert_eq!((c.status().await?.as_str(), c.queued().await?), ("reembolsada", vec![]));
    Ok(())
}

/// The refund had a wrong day: it is undone and recorded again, after the client paid the invoice.
#[laravel::test]
async fn a_refund_that_is_recorded_again_closes_the_difference(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    let invoice = c.undone_after_the_issue().await?;
    c.pay(c.receivable(invoice).await?, 5_000).await?;
    let again = c.refund(3_000).await?;
    assert_eq!(c.splits().await?, [(3_000, 0), (3_000, 0)]);
    assert_eq!(c.listed().await?, vec![]);
    assert!(c.bill(3_000).await.is_err(), "the other party paid it");
    // Nothing is left for the firm: what comes on top belongs to the client.
    c.refund(1_000).await?;
    assert_eq!(c.splits().await?.last(), Some(&(0, 1_000)));
    c.undo(again).await?;
    assert_eq!(c.listed().await?, owed(3_000));
    Ok(())
}

/// One payment of the other party can close the difference and a part of the open invoice.
#[laravel::test]
async fn a_refund_pays_the_difference_before_the_open_invoice(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    let title = c.receivable(c.undone_after_the_issue().await?).await?;
    let open = query!("SELECT status FROM finance_titles WHERE id={title}");
    c.refund(3_000).await?;
    assert_eq!(
        (c.listed().await?, open.scalar::<String>().await?),
        (vec![], Some("aberto".to_owned()))
    );
    c.undo(finance_entry_of_the_last_refund(&c).await?).await?;
    c.refund(9_000).await?;
    assert_eq!(c.splits().await?[2..], [(3_000, 0), (5_000, 1_000)]);
    let open = query!("SELECT status FROM finance_titles WHERE id={title}");
    assert_eq!(
        (c.listed().await?, open.scalar::<String>().await?),
        (vec![], Some("quitado".to_owned()))
    );
    Ok(())
}

async fn finance_entry_of_the_last_refund(c: &Costs) -> laravel::Result<i64> {
    let entry = query!(
        "SELECT firm_entry_id FROM case_expense_opponent_reimbursements WHERE expense_id={c.expense} ORDER BY id DESC LIMIT 1"
    );
    Ok(entry.scalar::<i64>().await?.expect("entry"))
}

/// The firm gave up asking the client, not the money of the other party. A smaller expense would hide what is owed.
#[laravel::test]
async fn what_was_given_up_can_still_come_from_the_other_party(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    let invoice = c.undone_after_the_issue().await?;
    c.pay(c.receivable(invoice).await?, 5_000).await?;
    case_expenses::give_up_difference(&c.shown(3_000)).await?;
    c.refund(4_000).await?;
    assert_eq!(c.splits().await?[1..], [(3_000, 0), (0, 1_000)]);
    assert_eq!(c.listed().await?, vec![]);
    Ok(())
}

#[laravel::test]
async fn an_expense_is_not_lowered_after_a_part_was_given_up(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    let invoice = c.undone_after_the_issue().await?;
    case_expenses::give_up_difference(&c.shown(3_000)).await?;
    invoicing::cancel(c.s.firm.id, invoice, "Fatura errada", c.s.admin.id).await?;
    let category = category(c.s.firm.id, "custas_adiantadas").await?;
    let save = async |amount: &str| {
        let form = json!({"legal_case_id":c.s.case.id,"incurred_on":"2027-02-10","amount_brl":amount,"category_id":category,
            "description":"Custas","reimbursable":true,"funding_state":"adiantada_escritorio_pendente","paid_on":"2027-02-10"});
        let path = format!("/erp/financeiro/despesas/{}", c.expense);
        app.put(&path).acting_as(&c.s.admin).json(form).await
    };
    save("20,00").await.assert_invalid(&["amount_brl"]);
    save("80,00").await.assert_redirect();
    assert_eq!(c.queued().await?, ["5000"]);
    Ok(())
}
