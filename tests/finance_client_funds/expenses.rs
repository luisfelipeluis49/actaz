use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) async fn statement_for(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64),
    receipt_ids: &[i64],
    expense_ids: &[i64],
    transferred_on: &str,
    proof_reference: &str,
) -> laravel::Result<i64> {
    client_funds::create_statement(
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
            transferred_on,
            proof_reference,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await
}

pub(super) async fn reverse(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    statement_id: i64,
    reversed_on: &str,
    reason: &str,
) -> laravel::Result<()> {
    client_funds::reverse_statement(
        firm_id,
        statement_id,
        client_funds::NewReversal {
            reversed_on,
            reason,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

async fn seed_expense_with_title(firm_id: i64, admin: &User, member_id: i64) -> laravel::Result<(i64, i64, i64, i64)> {
    let contact = client(firm_id, "Cliente com despesa").await?;
    let legal_case = create!(LegalCase::factory() { firm_id, contact_id: Some(contact) }).await?;
    let expense_id = case_expenses::create(
        firm_id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-05-01",
            amount_cents: 2_500,
            category_id: category(firm_id, "custas_adiantadas").await?,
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
        VALUES({firm_id},{expense_id},'test/client-funds/receipt.enc',repeat('a',64),1,'application/pdf',{encrypted_name},{encrypted_key})")
        .insert().await?;
    let title_id =
        case_expenses::request_reimbursement(firm_id, &[expense_id], "2027-05-20", member_id, admin.id).await?;
    Ok((contact, legal_case.id, expense_id, title_id))
}

async fn first_statement(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
    case_id: i64,
    accounts: (i64, i64),
    expense_id: i64,
) -> laravel::Result<i64> {
    let first_receipt = receipt(
        firm_id,
        admin,
        member_id,
        contact,
        accounts.0,
        Some(case_id),
        "2027-05-10",
        8_000,
    )
    .await?;
    statement_for(
        firm_id,
        admin,
        member_id,
        accounts,
        &[first_receipt],
        &[expense_id],
        "2027-05-18",
        "TRF-despesa",
    )
    .await
}

async fn assert_reimbursement_booked(
    firm_id: i64,
    statement_id: i64,
    title_id: i64,
    expense_id: i64,
) -> laravel::Result<()> {
    assert_eq!(
        query!(
            "SELECT expenses_cents,net_cents FROM client_fund_statements WHERE firm_id={firm_id} AND id={statement_id}"
        )
        .select_one_as::<(i64, i64)>()
        .await?
        .unwrap(),
        (2_500, 5_500)
    );
    assert_eq!(
        query!(
            "SELECT count(*) FROM finance_title_settlements WHERE firm_id={firm_id} AND title_id={title_id} AND reversed_by_entry_id IS NULL"
        )
        .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_settlement_allocations WHERE firm_id={firm_id} AND title_id={title_id} AND expense_id={expense_id} AND source='client' AND amount_cents=2500")
            .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(case_expenses::one(firm_id, expense_id).await?.status, "reembolsada");
    assert_eq!(
        query!("SELECT count(*) FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm_id} AND e.direction='entrada' AND e.amount_cents=2500 AND c.code='reembolso_despesas'")
            .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(query!("SELECT e.amount_cents FROM client_fund_statement_items i JOIN finance_entries e ON e.firm_id=i.firm_id AND e.id=i.expense_liability_entry_id WHERE i.firm_id={firm_id} AND i.statement_id={statement_id}")
        .scalar::<i64>().await?, Some(2_500));
    Ok(())
}

async fn assert_printed_and_undo_blocked(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    statement_id: i64,
    title_id: i64,
) -> laravel::Result<i64> {
    let printed_expense = client_funds::statement_expenses(firm_id, statement_id).await?.remove(0);
    assert_eq!(printed_expense.description, "Despesa comprovada");
    assert_eq!(printed_expense.incurred_on, "2027-05-01");
    assert_eq!(printed_expense.proof_reference.as_deref(), Some("comprovante.pdf"));
    let settlement_id = query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm_id} AND title_id={title_id} AND reversed_by_entry_id IS NULL")
        .scalar::<i64>().await?.unwrap();
    let blocked_undo = finance::undo_title_settlement(firm_id, settlement_id, member_id, admin.id, "2027-05-19").await;
    assert_eq!(blocked_undo.unwrap_err().status(), 422);
    Ok(settlement_id)
}

async fn assert_second_statement_rejected(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
    case_id: i64,
    accounts: (i64, i64),
    expense_id: i64,
) -> laravel::Result<()> {
    let second = receipt(
        firm_id,
        admin,
        member_id,
        contact,
        accounts.0,
        Some(case_id),
        "2027-05-11",
        3_000,
    )
    .await?;
    let duplicate = statement_for(
        firm_id,
        admin,
        member_id,
        accounts,
        &[second],
        &[expense_id],
        "2027-05-19",
        "TRF-duplicada",
    )
    .await;
    assert!(duplicate.is_err());
    assert_expense_linked_once(firm_id, expense_id).await
}

async fn assert_expense_linked_once(firm_id: i64, expense_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!(
            "SELECT count(*) FROM client_fund_statement_expenses WHERE firm_id={firm_id} AND expense_id={expense_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(1)
    );
    Ok(())
}

async fn assert_reversal_restores_fund(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    statement_id: i64,
    settlement_id: i64,
) -> laravel::Result<()> {
    reverse(
        firm_id,
        admin,
        member_id,
        statement_id,
        "2027-05-20",
        "Corrigir prestação",
    )
    .await?;
    assert_eq!(query!("SELECT count(*) FROM finance_title_settlements WHERE firm_id={firm_id} AND id={settlement_id} AND reversed_by_entry_id IS NOT NULL").scalar::<i64>().await?,Some(1));
    assert_eq!(
        client_funds::client_fund_balances(firm_id).await?[0].balance_cents,
        "11000"
    );
    Ok(())
}

#[laravel::test]
async fn retained_expense_uses_its_reimbursement_title_once(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let (contact, case_id, expense_id, title_id) = seed_expense_with_title(firm.id, &admin, member_id).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let statement_id = first_statement(
        firm.id,
        &admin,
        member_id,
        contact,
        case_id,
        (holding, office),
        expense_id,
    )
    .await?;
    assert_reimbursement_booked(firm.id, statement_id, title_id, expense_id).await?;
    let settlement_id = assert_printed_and_undo_blocked(firm.id, &admin, member_id, statement_id, title_id).await?;
    assert_second_statement_rejected(
        firm.id,
        &admin,
        member_id,
        contact,
        case_id,
        (holding, office),
        expense_id,
    )
    .await?;
    assert_reversal_restores_fund(firm.id, &admin, member_id, statement_id, settlement_id).await
}

pub(super) async fn partially_reimbursed_expense(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    legal_case_id: i64,
) -> laravel::Result<i64> {
    let expense_id = case_expenses::create(
        firm_id,
        case_expenses::NewExpense {
            legal_case_id,
            incurred_on: "2027-05-01",
            amount_cents: 10_000,
            category_id: category(firm_id, "custas_adiantadas").await?,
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
        VALUES({firm_id},{expense_id},'test/client-funds/partial.enc',repeat('b',64),1,'application/pdf',{encrypted_name},{encrypted_key})")
        .insert().await?;
    let bank = account(firm_id, admin, "banco", "Conta da parte contrária").await?;
    case_expenses::opponent_reimbursement(firm_id, expense_id, bank, 4_000, "2027-05-05", member_id, admin.id).await?;
    Ok(expense_id)
}

async fn assert_partial_statement_totals(firm_id: i64, statement_id: i64, expense_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!(
            "SELECT expenses_cents,net_cents FROM client_fund_statements WHERE firm_id={firm_id} AND id={statement_id}"
        )
        .select_one_as::<(i64, i64)>()
        .await?,
        Some((6_000, 4_000))
    );
    assert_eq!(query!("SELECT amount_cents FROM client_fund_statement_expenses WHERE firm_id={firm_id} AND statement_id={statement_id} AND expense_id={expense_id}").scalar::<i64>().await?,Some(6_000));
    Ok(())
}

async fn assert_partial_remainder_restored(firm_id: i64, expense_id: i64) -> laravel::Result<()> {
    let expense = case_expenses::one(firm_id, expense_id).await?;
    assert_eq!(expense.status, "registrada");
    assert_eq!(expense.funding_state, "adiantada_escritorio_pendente");
    assert_eq!(
        client_funds::client_fund_balances(firm_id).await?[0].balance_cents,
        "10000"
    );
    Ok(())
}

async fn reverse_partial_statement(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    statement_id: i64,
    expense_id: i64,
) -> laravel::Result<()> {
    reverse(
        firm_id,
        admin,
        member_id,
        statement_id,
        "2027-05-19",
        "Corrigir reembolso",
    )
    .await?;
    assert_partial_remainder_restored(firm_id, expense_id).await
}

#[laravel::test]
async fn retained_expense_deducts_only_the_unreimbursed_remainder(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente reembolso parcial").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let expense_id = partially_reimbursed_expense(firm.id, &admin, member_id, legal_case.id).await?;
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
    let statement_id = statement_for(
        firm.id,
        &admin,
        member_id,
        (holding, office),
        &[receipt_id],
        &[expense_id],
        "2027-05-18",
        "TRF-partial-expense",
    )
    .await?;
    assert_partial_statement_totals(firm.id, statement_id, expense_id).await?;
    reverse_partial_statement(firm.id, &admin, member_id, statement_id, expense_id).await
}

/// The case changed its client while the old one still owes the expense: the new one does not pay it.
#[laravel::test]
async fn money_of_a_client_pays_no_receivable_of_another_one(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let (_, case_id, expense_id, _) = seed_expense_with_title(firm.id, &admin, member_id).await?;
    let new_client = client(firm.id, "Cliente que assumiu o processo").await?;
    query!("UPDATE legal_cases SET contact_id={new_client} WHERE id={case_id}")
        .update()
        .await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let (case, day) = (Some(case_id), "2027-05-10");
    let money = receipt(firm.id, &admin, member_id, new_client, holding, case, day, 10_000).await?;
    app.get(PATH)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("expenses", json!([]));
    let accounts = (holding, office);
    let paid = statement_for(
        firm.id,
        &admin,
        member_id,
        accounts,
        &[money],
        &[expense_id],
        day,
        "TRF-1",
    )
    .await;
    assert_eq!(paid.expect_err("another person owes it").status(), 404);
    Ok(())
}
