use super::expenses::{reverse, statement_for};
use super::*;

async fn reimbursed_invoice_expense(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    legal_case_id: i64,
) -> laravel::Result<i64> {
    let expense_id = reimbursable_expense_with_receipt(firm_id, admin, member_id, legal_case_id, 10_000).await?;
    let opponent_account = account(firm_id, admin, "banco", "Conta reembolso parcial").await?;
    case_expenses::opponent_reimbursement(
        firm_id,
        expense_id,
        opponent_account,
        4_000,
        "2027-05-05",
        member_id,
        admin.id,
    )
    .await?;
    Ok(expense_id)
}

async fn assert_statement_blocks_invoice(
    firm_id: i64,
    admin: &User,
    contact: i64,
    statement_id: i64,
    expense_id: i64,
) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT expenses_cents FROM client_fund_statements WHERE firm_id={firm_id} AND id={statement_id}")
            .scalar::<i64>()
            .await?,
        Some(6_000),
        "the statement deducts the same remaining amount available to invoice billing"
    );
    assert!(
        invoicing::create_draft_with_expenses(
            firm_id,
            contact,
            &[],
            &[expense_id],
            "2027-05-01",
            false,
            None,
            None,
            admin.id
        )
        .await
        .is_err(),
        "an active statement blocks invoice billing"
    );
    Ok(())
}

async fn invoice_after_reversal(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
    statement_id: i64,
    expense_id: i64,
) -> laravel::Result<i64> {
    reverse(
        firm_id,
        admin,
        member_id,
        statement_id,
        "2027-05-19",
        "Reverter para faturamento",
    )
    .await?;
    let invoice_id = invoicing::create_draft_with_expenses(
        firm_id,
        contact,
        &[],
        &[expense_id],
        "2027-05-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let line = invoicing::draft_items(firm_id, invoice_id, (0, false))
        .await?
        .into_iter()
        .find(|item| item.kind == "despesa")
        .unwrap();
    assert_eq!(
        line.amount_cents, "6000",
        "the invoice uses the same outstanding calculation as the statement"
    );
    Ok(invoice_id)
}

async fn assert_invoice_blocks_statement(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64),
    receipt_id: i64,
    expense_id: i64,
) -> laravel::Result<()> {
    assert!(
        statement_for(
            firm_id,
            admin,
            member_id,
            accounts,
            &[receipt_id],
            &[expense_id],
            "2027-05-20",
            "TRF-exclusividade-2",
        )
        .await
        .is_err(),
        "an invoice reservation blocks statement deductions"
    );
    Ok(())
}

async fn second_statement_after_invoice(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    case_id: i64,
    accounts: (i64, i64),
    receipt_id: i64,
) -> laravel::Result<(i64, i64)> {
    let second_expense_id = reimbursable_expense_with_receipt(firm_id, admin, member_id, case_id, 2_000).await?;
    let second_statement_id = statement_for(
        firm_id,
        admin,
        member_id,
        accounts,
        &[receipt_id],
        &[second_expense_id],
        "2027-05-21",
        "TRF-exclusividade-3",
    )
    .await?;
    Ok((second_expense_id, second_statement_id))
}

async fn assert_invoice_reservation_blocks_expense(
    firm_id: i64,
    invoice_id: i64,
    expense_id: i64,
) -> laravel::Result<()> {
    let direct_invoice_reservation = db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.case_expense_invoice','on',true)")
            .statement()
            .await?;
        tx.query("UPDATE case_expenses SET invoice_id=$1 WHERE firm_id=$2 AND id=$3")
            .bind(invoice_id)
            .bind(firm_id)
            .bind(expense_id)
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(
        direct_invoice_reservation.is_err(),
        "the database rejects invoice reservation of an active statement expense"
    );
    Ok(())
}

async fn empty_statement_for_spare_receipt(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
    case_id: i64,
    accounts: (i64, i64),
) -> laravel::Result<(i64, i64)> {
    let spare_receipt_id = receipt(
        firm_id,
        admin,
        member_id,
        contact,
        accounts.0,
        Some(case_id),
        "2027-05-22",
        1_000,
    )
    .await?;
    let empty_statement_id = statement_for(
        firm_id,
        admin,
        member_id,
        accounts,
        &[spare_receipt_id],
        &[],
        "2027-05-22",
        "TRF-exclusividade-4",
    )
    .await?;
    let receipt_entry_id =
        query!("SELECT entry_id FROM client_fund_receipts WHERE firm_id={firm_id} AND id={spare_receipt_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    Ok((empty_statement_id, receipt_entry_id))
}

async fn assert_statement_deduction_blocked(
    firm_id: i64,
    expense_id: i64,
    empty_statement_id: i64,
    receipt_entry_id: i64,
    second_statement_id: i64,
) -> laravel::Result<()> {
    let direct_statement_deduction = query!("INSERT INTO client_fund_statement_expenses(firm_id,statement_id,expense_id,entry_id,amount_cents,previous_status,previous_funding_state)
        VALUES({firm_id},{empty_statement_id},{expense_id},{receipt_entry_id},6000,'registrada','adiantada_escritorio_pendente')").insert().await;
    assert!(
        direct_statement_deduction.is_err(),
        "the database rejects statement deduction of an invoice-reserved expense"
    );
    assert_eq!(
        query!("SELECT count(*) FROM client_fund_statement_expenses WHERE firm_id={firm_id} AND statement_id={second_statement_id}")
            .scalar::<i64>().await?,
        Some(1)
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn assert_reservations_are_exclusive(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
    case_id: i64,
    accounts: (i64, i64),
    receipt_id: i64,
    invoice_id: i64,
    expense_id: i64,
) -> laravel::Result<()> {
    let (second_expense_id, second_statement_id) =
        second_statement_after_invoice(firm_id, admin, member_id, case_id, accounts, receipt_id).await?;
    assert_invoice_reservation_blocks_expense(firm_id, invoice_id, second_expense_id).await?;
    let (empty_statement_id, receipt_entry_id) =
        empty_statement_for_spare_receipt(firm_id, admin, member_id, contact, case_id, accounts).await?;
    assert_statement_deduction_blocked(
        firm_id,
        expense_id,
        empty_statement_id,
        receipt_entry_id,
        second_statement_id,
    )
    .await
}

async fn exclusive_statement(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
    case_id: i64,
    accounts: (i64, i64),
    expense_id: i64,
) -> laravel::Result<(i64, i64)> {
    let receipt_id = receipt(
        firm_id,
        admin,
        member_id,
        contact,
        accounts.0,
        Some(case_id),
        "2027-05-10",
        10_000,
    )
    .await?;
    let statement_id = statement_for(
        firm_id,
        admin,
        member_id,
        accounts,
        &[receipt_id],
        &[expense_id],
        "2027-05-18",
        "TRF-exclusividade-1",
    )
    .await?;
    Ok((receipt_id, statement_id))
}

#[laravel::test]
async fn invoice_and_client_fund_expense_allocations_are_mutually_exclusive_and_share_outstanding_cents(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente invoice e prestação").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let expense_id = reimbursed_invoice_expense(firm.id, &admin, member_id, legal_case.id).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia compartilhada").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let accounts = (holding, office);
    let (receipt_id, statement_id) =
        exclusive_statement(firm.id, &admin, member_id, contact, legal_case.id, accounts, expense_id).await?;
    assert_statement_blocks_invoice(firm.id, &admin, contact, statement_id, expense_id).await?;
    let invoice_id = invoice_after_reversal(firm.id, &admin, member_id, contact, statement_id, expense_id).await?;
    assert_invoice_blocks_statement(firm.id, &admin, member_id, accounts, receipt_id, expense_id).await?;
    assert_reservations_are_exclusive(
        firm.id,
        &admin,
        member_id,
        contact,
        legal_case.id,
        accounts,
        receipt_id,
        invoice_id,
        expense_id,
    )
    .await
}
