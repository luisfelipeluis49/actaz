use super::*;
use crate::common::encrypted::plain;

async fn racing_statement(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64),
    receipt_ids: &[i64],
    expense_ids: &[i64],
) -> laravel::Result<i64> {
    let statement_id = client_funds::create_statement(
        firm_id,
        client_funds::NewStatement {
            receipt_ids,
            fee_cents: 0,
            fee_for: None,
            authorization_id: None,
            expense_ids,
            tax_cents: 0,
            tax_description: None,
            holding_account_id: accounts.0,
            firm_account_id: accounts.1,
            destination_account_id: accounts.1,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-corrida",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(statement_id)
}

async fn racing_invoice(firm_id: i64, admin: &User, contact: i64, expense_ids: &[i64]) -> laravel::Result<i64> {
    let invoice_id = invoicing::create_draft_with_expenses(
        firm_id,
        contact,
        &[],
        expense_ids,
        "2027-05-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    Ok(invoice_id)
}

async fn assert_one_racing_winner(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
    accounts: (i64, i64),
    ids: (i64, i64),
) {
    let receipt_ids = [ids.0];
    let expense_ids = [ids.1];
    let statement = racing_statement(firm_id, admin, member_id, accounts, &receipt_ids, &expense_ids);
    let invoice = racing_invoice(firm_id, admin, contact, &expense_ids);
    let (statement, invoice) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(statement, invoice)
    })
    .await
    .expect("invoice and statement locking must not deadlock");
    assert_ne!(
        statement.is_ok(),
        invoice.is_ok(),
        "exactly one competing reservation may commit"
    );
}

#[laravel::test]
async fn invoice_reservation_racing_client_fund_deduction_has_one_winner(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente corrida de alocação").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let expense_id = reimbursable_expense_with_receipt(firm.id, &admin, member_id, legal_case.id, 8_000).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia corrida").await?;
    let office = account(firm.id, &admin, "banco", "Conta para corrida").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-10",
        8_000,
    )
    .await?;
    assert_one_racing_winner(
        firm.id,
        &admin,
        member_id,
        contact,
        (holding, office),
        (receipt_id, expense_id),
    )
    .await;
    Ok(())
}

async fn reversal_statement(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64),
    receipt_id: i64,
) -> laravel::Result<i64> {
    let statement_id = client_funds::create_statement(
        firm_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            fee_for: None,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: accounts.0,
            firm_account_id: accounts.1,
            destination_account_id: accounts.1,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-reversal",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(statement_id)
}

async fn assert_generic_reversals_blocked(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    statement_id: i64,
    receipt_id: i64,
) -> laravel::Result<i64> {
    let payout_entry_id = query!("SELECT payout_entry_id FROM client_fund_statement_items WHERE firm_id={firm_id} AND statement_id={statement_id}")
        .scalar::<i64>().await?.unwrap();
    let generic_payout_reversal = finance::reverse_entry(
        firm_id,
        payout_entry_id,
        "Tentativa genérica",
        member_id,
        admin.id,
        "2027-05-19",
    )
    .await;
    assert_eq!(generic_payout_reversal.unwrap_err().status(), 422);
    let receipt_entry_id =
        query!("SELECT entry_id FROM client_fund_receipts WHERE firm_id={firm_id} AND id={receipt_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let generic_receipt_reversal = finance::reverse_entry(
        firm_id,
        receipt_entry_id,
        "Tentativa genérica",
        member_id,
        admin.id,
        "2027-05-19",
    )
    .await;
    assert_eq!(generic_receipt_reversal.unwrap_err().status(), 422);
    Ok(payout_entry_id)
}

async fn reverse_receipt_fund(firm_id: i64, admin: &User, member_id: i64, receipt_id: i64) -> laravel::Result<()> {
    client_funds::reverse_receipt(
        firm_id,
        receipt_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-20",
            reason: "Crédito cancelado",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert!(client_funds::client_fund_balances(firm_id).await?.is_empty());
    assert_eq!(
        query!(
            "SELECT count(*) FROM client_fund_receipt_reversals WHERE firm_id={firm_id} AND receipt_id={receipt_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(1)
    );
    Ok(())
}

#[laravel::test]
async fn client_fund_statement_and_receipt_reversals_are_the_only_reversal_path(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente com estorno dedicado").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 6_500).await?;
    let statement_id = reversal_statement(firm.id, &admin, member_id, (holding, office), receipt_id).await?;
    let payout_entry_id =
        assert_generic_reversals_blocked(firm.id, &admin, member_id, statement_id, receipt_id).await?;
    client_funds::reverse_statement(
        firm.id,
        statement_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-19",
            reason: "Corrigir transferência",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        client_funds::client_fund_balances(firm.id).await?[0].balance_cents,
        "6500"
    );
    assert_eq!(
        query!("SELECT count(*) FROM finance_entries WHERE firm_id={firm.id} AND reverses_entry_id={payout_entry_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    reverse_receipt_fund(firm.id, &admin, member_id, receipt_id).await
}

async fn seed_merge_records(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    source: i64,
    accounts: (i64, i64),
) -> laravel::Result<(i64, i64, i64)> {
    let receipt_id = receipt(firm_id, admin, member_id, source, accounts.0, None, "2027-05-10", 500).await?;
    let open_receipt_id = receipt(firm_id, admin, member_id, source, accounts.0, None, "2027-05-11", 700).await?;
    let statement_id = client_funds::create_statement(
        firm_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            fee_for: None,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: accounts.0,
            firm_account_id: accounts.1,
            destination_account_id: accounts.1,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-merge",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok((receipt_id, open_receipt_id, statement_id))
}

async fn assert_authorization_and_statement_moved(
    firm_id: i64,
    target: i64,
    authorization: i64,
    statement_id: i64,
) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT contact_id FROM fee_retention_authorizations WHERE firm_id={firm_id} AND id={authorization}")
            .scalar::<i64>()
            .await?,
        Some(target)
    );
    assert_eq!(
        query!("SELECT contact_id FROM client_fund_statements WHERE firm_id={firm_id} AND id={statement_id}")
            .scalar::<i64>()
            .await?,
        Some(target)
    );
    Ok(())
}

async fn assert_merged_fund_records(
    firm_id: i64,
    target: i64,
    receipts: (i64, i64),
    ids: (i64, i64),
) -> laravel::Result<()> {
    let (receipt_id, open_receipt_id) = receipts;
    let (authorization, statement_id) = ids;
    assert_eq!(
        query!("SELECT contact_id FROM client_fund_receipts WHERE firm_id={firm_id} AND id={receipt_id}")
            .scalar::<i64>()
            .await?,
        Some(target)
    );
    assert_authorization_and_statement_moved(firm_id, target, authorization, statement_id).await?;
    assert_eq!(
        query!("SELECT contact_id FROM client_fund_receipts WHERE firm_id={firm_id} AND id={open_receipt_id}")
            .scalar::<i64>()
            .await?,
        Some(target)
    );
    assert_eq!(
        plain(&client_funds::bank_details(firm_id, target).await?).map(String::as_str),
        Some("pix-merge@example.test")
    );
    assert_eq!(
        query!("SELECT count(*) FROM client_fund_receipts WHERE firm_id={firm_id} AND contact_id={target}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    Ok(())
}

#[laravel::test]
async fn contact_merge_moves_fund_records_and_anonymization_keeps_them(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let source = client(firm.id, "Cliente origem").await?;
    let target = client(firm.id, "Cliente destino").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let (receipt_id, open_receipt_id, statement_id) =
        seed_merge_records(firm.id, &admin, member_id, source, (holding, office)).await?;
    let authorization = client_funds::create_fee_authorization(
        firm.id,
        source,
        None,
        "autorizacao_especial",
        "Doc",
        None,
        Some("2027-05-10"),
        member_id,
        admin.id,
    )
    .await?;
    client_funds::set_bank_details(firm.id, source, "pix-merge@example.test", admin.id).await?;
    let actor = admin.clone();
    app.post(format!("/erp/crm/contatos/{source}/mesclar"))
        .acting_as(&actor)
        .form([("target_contact_id", target.to_string())])
        .await
        .assert_redirect();
    assert_merged_fund_records(
        firm.id,
        target,
        (receipt_id, open_receipt_id),
        (authorization, statement_id),
    )
    .await
}

#[laravel::test]
async fn client_anonymization_keeps_client_fund_records(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente com saldo").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 2_300).await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    query!(
        "UPDATE legal_cases SET status='closed',closed_on='2020-01-01' WHERE firm_id={firm.id} AND id={legal_case.id}"
    )
    .update()
    .await?;
    assert_eq!(crm_retention::sweep_firm(firm.id, date("2035-01-02")).await?, 0);
    assert_eq!(
        query!("SELECT name FROM contacts WHERE firm_id={firm.id} AND id={contact}")
            .scalar::<String>()
            .await?,
        Some("Cliente com saldo".to_owned())
    );
    assert_eq!(
        query!("SELECT count(*) FROM client_fund_receipts WHERE firm_id={firm.id} AND id={receipt_id} AND contact_id={contact}")
            .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(
        client_funds::client_fund_balances(firm.id).await?[0].balance_cents,
        "2300"
    );
    Ok(())
}

#[laravel::test]
async fn client_fund_statement_starts_the_shared_financial_retention_window(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente com prestação encerrada").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    query!(
        "UPDATE legal_cases SET status='closed',closed_on='2020-01-01' WHERE firm_id={firm.id} AND id={legal_case.id}"
    )
    .update()
    .await?;
    query!("UPDATE contacts SET contract_mandate_ended_on='2020-01-01' WHERE firm_id={firm.id} AND id={contact}")
        .update()
        .await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia de retenção").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let destination = account(firm.id, &admin, "banco", "Conta de transferência").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 2_500).await?;
    let statement = client_funds::NewStatement {
        receipt_ids: &[receipt_id],
        fee_cents: 0,
        fee_for: None,
        authorization_id: None,
        expense_ids: &[],
        tax_cents: 0,
        tax_description: None,
        holding_account_id: holding,
        firm_account_id: office,
        destination_account_id: destination,
        transferred_on: "2027-05-11",
        proof_reference: "TRF retenção",
        created_by: member_id,
        audit_user_id: admin.id,
    };
    client_funds::create_statement(firm.id, statement).await?;
    assert!(client_funds::client_fund_balances(firm.id).await?.is_empty());
    assert_eq!(crm_retention::sweep_firm(firm.id, date("2032-12-31")).await?, 0);
    assert_eq!(crm_retention::sweep_firm(firm.id, date("2033-01-01")).await?, 1);
    Ok(())
}
