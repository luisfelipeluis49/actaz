use super::*;

#[laravel::test]
async fn retained_expense_uses_its_reimbursement_title_once(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente com despesa").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let expense_id = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-05-01",
            amount_cents: 2_500,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Despesa comprovada",
            supplier: Some("Tribunal"),
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-01"),
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let encrypted_name = laravel::crypt::encrypt_string("comprovante.pdf")?;
    let encrypted_key = laravel::crypt::encrypt_string("test-data-key")?;
    query!("INSERT INTO case_expense_receipts(firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted)
        VALUES({firm.id},{expense_id},'test/client-funds/receipt.enc',repeat('a',64),1,'application/pdf',{encrypted_name},{encrypted_key})")
        .insert().await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-20", member_id, admin.id).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let first_receipt = receipt(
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
    let second_receipt = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-11",
        3_000,
    )
    .await?;
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[first_receipt],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[expense_id],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-despesa",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!(
            "SELECT expenses_cents,net_cents FROM client_fund_statements WHERE firm_id={firm.id} AND id={statement_id}"
        )
        .select_one_as::<(i64, i64)>()
        .await?
        .unwrap(),
        (2_500, 5_500)
    );
    assert_eq!(
        query!("SELECT count(*) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL")
            .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_settlement_allocations WHERE firm_id={firm.id} AND title_id={title_id} AND expense_id={expense_id} AND source='client' AND amount_cents=2500")
            .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(case_expenses::one(firm.id, expense_id).await?.status, "reembolsada");
    assert_eq!(
        query!("SELECT count(*) FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND e.direction='entrada' AND e.amount_cents=2500 AND c.code='reembolso_despesas'")
            .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(query!("SELECT e.amount_cents FROM client_fund_statement_items i JOIN finance_entries e ON e.firm_id=i.firm_id AND e.id=i.expense_liability_entry_id WHERE i.firm_id={firm.id} AND i.statement_id={statement_id}")
        .scalar::<i64>().await?, Some(2_500));
    let printed_expense = client_funds::statement_expenses(firm.id, statement_id).await?.remove(0);
    assert_eq!(printed_expense.description, "Despesa comprovada");
    assert_eq!(printed_expense.incurred_on, "2027-05-01");
    assert_eq!(printed_expense.proof_reference.as_deref(), Some("comprovante.pdf"));
    let settlement_id = query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL")
        .scalar::<i64>().await?.unwrap();
    let blocked_undo = finance::undo_title_settlement(firm.id, settlement_id, member_id, admin.id, "2027-05-19").await;
    assert_eq!(blocked_undo.unwrap_err().status(), 422);
    let duplicate = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[second_receipt],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[expense_id],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-19",
            proof_reference: "TRF-duplicada",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(duplicate.is_err());
    assert_eq!(
        query!(
            "SELECT count(*) FROM client_fund_statement_expenses WHERE firm_id={firm.id} AND expense_id={expense_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(1)
    );
    client_funds::reverse_statement(
        firm.id,
        statement_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-20",
            reason: "Corrigir prestação",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(query!("SELECT count(*) FROM finance_title_settlements WHERE firm_id={firm.id} AND id={settlement_id} AND reversed_by_entry_id IS NOT NULL").scalar::<i64>().await?,Some(1));
    assert_eq!(
        client_funds::client_fund_balances(firm.id).await?[0].balance_cents,
        "11000"
    );
    Ok(())
}

#[laravel::test]
async fn retained_expense_deducts_only_the_unreimbursed_remainder(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente reembolso parcial").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let expense_id = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-05-01",
            amount_cents: 10_000,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Despesa parcial comprovada",
            supplier: None,
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-01"),
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let encrypted_name = laravel::crypt::encrypt_string("recibo-custas.pdf")?;
    let encrypted_key = laravel::crypt::encrypt_string("test-data-key")?;
    query!("INSERT INTO case_expense_receipts(firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted)
        VALUES({firm.id},{expense_id},'test/client-funds/partial.enc',repeat('b',64),1,'application/pdf',{encrypted_name},{encrypted_key})")
        .insert().await?;
    let bank = account(firm.id, &admin, "banco", "Conta da parte contrária").await?;
    case_expenses::opponent_reimbursement(firm.id, expense_id, bank, 4_000, "2027-05-05", member_id, admin.id).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-10",
        10_000,
    )
    .await?;
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[expense_id],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-partial-expense",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!(
            "SELECT expenses_cents,net_cents FROM client_fund_statements WHERE firm_id={firm.id} AND id={statement_id}"
        )
        .select_one_as::<(i64, i64)>()
        .await?,
        Some((6_000, 4_000))
    );
    assert_eq!(query!("SELECT amount_cents FROM client_fund_statement_expenses WHERE firm_id={firm.id} AND statement_id={statement_id} AND expense_id={expense_id}").scalar::<i64>().await?,Some(6_000));
    client_funds::reverse_statement(
        firm.id,
        statement_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-19",
            reason: "Corrigir reembolso",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let expense = case_expenses::one(firm.id, expense_id).await?;
    assert_eq!(expense.status, "registrada");
    assert_eq!(expense.funding_state, "adiantada_escritorio_pendente");
    assert_eq!(
        client_funds::client_fund_balances(firm.id).await?[0].balance_cents,
        "10000"
    );
    Ok(())
}

#[laravel::test]
async fn invoice_and_client_fund_expense_allocations_are_mutually_exclusive_and_share_outstanding_cents(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente invoice e prestação").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let expense_id = reimbursable_expense_with_receipt(firm.id, &admin, member_id, legal_case.id, 10_000).await?;
    let opponent_account = account(firm.id, &admin, "banco", "Conta reembolso parcial").await?;
    case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        opponent_account,
        4_000,
        "2027-05-05",
        member_id,
        admin.id,
    )
    .await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia compartilhada").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-10",
        10_000,
    )
    .await?;
    let receipt_ids = [receipt_id];
    let expense_ids = [expense_id];
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &receipt_ids,
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &expense_ids,
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-exclusividade-1",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!("SELECT expenses_cents FROM client_fund_statements WHERE firm_id={firm.id} AND id={statement_id}")
            .scalar::<i64>()
            .await?,
        Some(6_000),
        "the statement deducts the same remaining amount available to invoice billing"
    );
    assert!(
        invoicing::create_draft_with_expenses(
            firm.id,
            contact,
            &[],
            &expense_ids,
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

    client_funds::reverse_statement(
        firm.id,
        statement_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-19",
            reason: "Reverter para faturamento",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let invoice_id = invoicing::create_draft_with_expenses(
        firm.id,
        contact,
        &[],
        &expense_ids,
        "2027-05-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let line = invoicing::draft_items(firm.id, invoice_id)
        .await?
        .into_iter()
        .find(|item| item.kind == "despesa")
        .unwrap();
    assert_eq!(
        line.amount_cents, "6000",
        "the invoice uses the same outstanding calculation as the statement"
    );
    assert!(
        client_funds::create_statement(
            firm.id,
            client_funds::NewStatement {
                receipt_ids: &[receipt_id],
                fee_cents: 0,
                authorization_id: None,
                expense_ids: &expense_ids,
                tax_cents: 0,
                tax_description: None,
                holding_account_id: holding,
                firm_account_id: office,
                destination_account_id: office,
                transferred_on: "2027-05-20",
                proof_reference: "TRF-exclusividade-2",
                created_by: member_id,
                audit_user_id: admin.id,
            },
        )
        .await
        .is_err(),
        "an invoice reservation blocks statement deductions"
    );

    let second_expense_id = reimbursable_expense_with_receipt(firm.id, &admin, member_id, legal_case.id, 2_000).await?;
    let second_expense_ids = [second_expense_id];
    let second_statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &second_expense_ids,
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-21",
            proof_reference: "TRF-exclusividade-3",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let direct_invoice_reservation = db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.case_expense_invoice','on',true)")
            .statement()
            .await?;
        tx.query("UPDATE case_expenses SET invoice_id=$1 WHERE firm_id=$2 AND id=$3")
            .bind(invoice_id)
            .bind(firm.id)
            .bind(second_expense_id)
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(
        direct_invoice_reservation.is_err(),
        "the database rejects invoice reservation of an active statement expense"
    );

    let spare_receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-22",
        1_000,
    )
    .await?;
    let empty_statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[spare_receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-22",
            proof_reference: "TRF-exclusividade-4",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let receipt_entry_id =
        query!("SELECT entry_id FROM client_fund_receipts WHERE firm_id={firm.id} AND id={spare_receipt_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let direct_statement_deduction = query!("INSERT INTO client_fund_statement_expenses(firm_id,statement_id,expense_id,entry_id,amount_cents,previous_status,previous_funding_state)
        VALUES({firm.id},{empty_statement_id},{expense_id},{receipt_entry_id},6000,'registrada','adiantada_escritorio_pendente')").insert().await;
    assert!(
        direct_statement_deduction.is_err(),
        "the database rejects statement deduction of an invoice-reserved expense"
    );
    assert_eq!(
        query!("SELECT count(*) FROM client_fund_statement_expenses WHERE firm_id={firm.id} AND statement_id={second_statement_id}")
            .scalar::<i64>().await?,
        Some(1)
    );
    Ok(())
}
