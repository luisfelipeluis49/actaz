use super::*;

#[test]
fn rule_6_business_day_deadlines_match_the_example_and_skip_national_holidays() {
    let example = client_funds::pass_on_deadline(date("2027-05-10"));
    assert_eq!(example.warning_on.to_string(), "2027-05-12");
    assert_eq!(example.critical_on.to_string(), "2027-05-17");
    let holiday = client_funds::pass_on_deadline(date("2026-04-30"));
    assert_eq!(holiday.warning_on.to_string(), "2026-05-05");
    assert_eq!(holiday.critical_on.to_string(), "2026-05-08");
}

#[laravel::test]
async fn receipt_books_a_liability_not_revenue_and_logs_only_ids_and_kind(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente de valores").await?;
    let account_id = account(firm.id, &admin, "transitoria_terceiros", "Transitória").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        account_id,
        None,
        "2027-05-10",
        125_500,
    )
    .await?;
    let row=query!("SELECT e.amount_cents,e.direction,c.nature,e.description FROM client_fund_receipts r JOIN finance_entries e ON e.firm_id=r.firm_id AND e.id=r.entry_id JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE r.firm_id={firm.id} AND r.id={receipt_id}")
        .select_one_as::<(i64,String,String,Encrypted<String>)>().await?.unwrap();
    assert_eq!(
        (row.0, row.1.as_str(), row.2.as_str()),
        (125_500, "entrada", "passivo_terceiros")
    );
    assert_eq!(row.3.as_str(), "Recebimento de valores de terceiros");
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.client_fund.received' AND subject_id={receipt_id}").scalar::<serde_json::Value>().await?,Some(json!({"kind":"levantamento"})));
    let balance = client_funds::client_fund_balances(firm.id).await?;
    assert_eq!(balance[0].balance_cents, "125500");
    assert!(
        query!("UPDATE client_fund_receipts SET gross_cents=1 WHERE firm_id={firm.id} AND id={receipt_id}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("DELETE FROM client_fund_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .delete()
            .await
            .is_err()
    );
    Ok(())
}

async fn client_paid_expense(firm_id: i64, admin: &User, member_id: i64, legal_case_id: i64) -> laravel::Result<i64> {
    case_expenses::create(
        firm_id,
        case_expenses::NewExpense {
            legal_case_id,
            incurred_on: "2027-05-01",
            amount_cents: 5_000,
            category_id: category(firm_id, "custas_adiantadas").await?,
            description: "Despesa",
            supplier: None,
            reimbursable: true,
            funding_state: "paga_pelo_cliente",
            paid_on: None,
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await
}

#[laravel::test]
async fn opponent_reimbursement_creates_a_fund_receipt_for_the_client(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente reembolso").await?;
    let legal_case =
        create!(LegalCase::factory(){firm_id:firm.id,contact_id:Some(contact),title:"Processo de reembolso"}).await?;
    let expense_id = client_paid_expense(firm.id, &admin, member_id, legal_case.id).await?;
    let account_id = account(firm.id, &admin, "banco", "Conta para reembolso").await?;
    case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        account_id,
        5_000,
        "2027-05-11",
        member_id,
        admin.id,
    )
    .await?;
    let row =
        query!("SELECT origin,gross_cents FROM client_fund_receipts WHERE firm_id={firm.id} AND contact_id={contact}")
            .select_one_as::<(String, i64)>()
            .await?
            .unwrap();
    assert_eq!(row, ("reembolso_parte_contraria".to_owned(), 5_000));
    Ok(())
}

#[laravel::test]
async fn critical_deadline_creates_one_internal_task(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente atrasado").await?;
    let account_id = account(firm.id, &admin, "transitoria_terceiros", "Transitória").await?;
    receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        account_id,
        None,
        "2027-05-10",
        10_000,
    )
    .await?;
    app.travel_to("2027-05-17T15:00:00Z".parse::<Timestamp>()?);
    assert_eq!(client_funds::sweep_critical_tasks().await?, 1);
    assert_eq!(client_funds::sweep_critical_tasks().await?, 0);
    assert_eq!(
        query!(
            "SELECT count(*) FROM tasks WHERE firm_id={firm.id} AND title='Repasse pendente de valores de terceiros'"
        )
        .scalar::<i64>()
        .await?,
        Some(1)
    );
    assert_eq!(
        query!("SELECT assignee_id,area,due_on::text FROM tasks WHERE firm_id={firm.id} AND title='Repasse pendente de valores de terceiros'")
            .select_one_as::<(Option<i64>,String,String)>().await?.unwrap(),
        (Some(admin.id), "adm".to_owned(), "2027-05-17".to_owned())
    );
    Ok(())
}

#[laravel::test]
async fn bank_details_are_encrypted_and_purged_at_zero_balance(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente PIX").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 3_500).await?;
    client_funds::set_bank_details(firm.id, contact, "pix-client@example.com", admin.id).await?;
    let stored = query!(
        "SELECT details_encrypted FROM client_fund_bank_details WHERE firm_id={firm.id} AND contact_id={contact}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    assert_eq!(stored.as_str(), "pix-client@example.com");
    assert!(!format!("{stored:?}").contains("pix-client@example.com"));
    client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            fee_for: None,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert!(client_funds::bank_details(firm.id, contact).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn direct_sql_cannot_overallocate_a_client_fund_receipt(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente sem saldo negativo").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 1_000).await?;
    let proof_reference = laravel::crypt::encrypt_string("DB-overalloc")?;
    let statement_id = query!("INSERT INTO client_fund_statements(firm_id,contact_id,year,number,gross_cents,fees_cents,expenses_cents,tax_cents,net_cents,holding_account_id,destination_account_id,transferred_on,proof_reference_encrypted,created_by)
        VALUES({firm.id},{contact},2027,98,1001,0,0,0,1001,{holding},{holding},'2027-05-18',{proof_reference},{member_id}) RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let receipt_entry_id =
        query!("SELECT entry_id FROM client_fund_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let passivo_category = category(firm.id, "valores_terceiros").await?;
    let payout_description = laravel::crypt::encrypt_string("Repasse de valores ao cliente")?;
    let payout_entry_id = query!("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by)
        VALUES({firm.id},{holding},{passivo_category},1000,'saida','2027-05-18','2027-05-01',{payout_description},{member_id}) RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let overallocated = query!("INSERT INTO client_fund_statement_items(firm_id,statement_id,receipt_id,origin,cleared_on,gross_cents,fee_cents,expense_cents,tax_cents,net_cents,payout_entry_id)
        VALUES({firm.id},{statement_id},{receipt_id},'outro','2027-05-10',1001,0,0,0,1001,{receipt_entry_id})")
        .insert().await;
    assert!(overallocated.is_err());
    query!("INSERT INTO client_fund_statement_items(firm_id,statement_id,receipt_id,origin,cleared_on,gross_cents,fee_cents,expense_cents,tax_cents,net_cents,payout_entry_id)
        VALUES({firm.id},{statement_id},{receipt_id},'outro','2027-05-10',1000,0,0,0,1000,{payout_entry_id})")
        .insert().await?;
    let reason = laravel::crypt::encrypt_string("Não pode estornar com alocação ativa")?;
    let receipt_reversal = query!("INSERT INTO client_fund_receipt_reversals(firm_id,receipt_id,reversal_entry_id,reversed_on,reason_encrypted,created_by)
        VALUES({firm.id},{receipt_id},{receipt_entry_id},'2027-05-19',{reason},{member_id})")
        .insert().await;
    assert!(receipt_reversal.is_err());
    Ok(())
}

#[laravel::test]
async fn cash_forecast_excludes_client_liability_and_transit_account_balance(app: Application) -> laravel::Result<()> {
    app.travel_to("2027-05-20T15:00:00Z".parse::<laravel::time::Timestamp>()?);
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente fora do caixa disponível").await?;
    let bank = account(firm.id, &admin, "banco", "Conta bancária").await?;
    let transit = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    receipt(firm.id, &admin, member_id, contact, bank, None, "2027-05-10", 10_000).await?;
    receipt(firm.id, &admin, member_id, contact, transit, None, "2027-05-10", 5_000).await?;
    finance::create_entry(
        firm.id,
        finance::NewEntry {
            account_id: bank,
            category_id: category(firm.id, "honorarios_contratuais").await?,
            amount_cents: 1_000,
            direction: "entrada",
            occurred_on: "2027-05-18",
            competence_month: "2027-05-01",
            description: "Honorário recebido",
            contact_id: None,
            legal_case_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let rows = finance_collection::cash_flow(firm.id, "2027-05-01", "2027-05-31", "month", None).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].realized_in_cents, "1000");
    assert_eq!(rows[0].running_balance_cents, "1000");
    Ok(())
}

#[laravel::test]
async fn zero_balance_cannot_be_created_without_a_statement_and_csv_escapes_formulas(_: Application) {
    assert_eq!(client_funds::csv_cell("=cmd"), "\"'=cmd\"");
    assert_eq!(client_funds::csv_cell("a,\"b\""), "\"a,\"\"b\"\"\"");
}

async fn statement_for_receipts(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64),
    receipt_ids: &[i64],
    fee_cents: i64,
    proof_reference: &str,
) -> laravel::Result<i64> {
    client_funds::create_statement(
        firm_id,
        client_funds::NewStatement {
            receipt_ids,
            fee_cents,
            fee_for: None,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: accounts.0,
            firm_account_id: accounts.1,
            destination_account_id: accounts.1,
            transferred_on: "2027-05-18",
            proof_reference,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await
}

#[laravel::test]
async fn statement_numbers_are_gapless_for_successful_statements(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente número").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let accounts = (holding, office);
    let first = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 100).await?;
    let second = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-11", 200).await?;
    let rejected = statement_for_receipts(firm.id, &admin, member_id, accounts, &[first], 101, "negativa").await;
    assert!(rejected.is_err());
    let (first_ids, second_ids) = ([first], [second]);
    let (first_result, second_result) = tokio::join!(
        statement_for_receipts(firm.id, &admin, member_id, accounts, &first_ids, 0, "one"),
        statement_for_receipts(firm.id, &admin, member_id, accounts, &second_ids, 0, "two"),
    );
    first_result?;
    second_result?;
    let numbers = query!("SELECT number FROM client_fund_statements WHERE firm_id={firm.id} ORDER BY number")
        .select_as::<(i64,)>()
        .await?;
    assert_eq!(numbers, vec![(1,), (2,)]);
    Ok(())
}

/// A closed case keeps the lawyer who left the firm. The task needs somebody who is still there (#519).
#[laravel::test]
async fn a_critical_task_never_goes_to_a_removed_lawyer(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente de caso encerrado").await?;
    let account_id = account(firm.id, &admin, "transitoria_terceiros", "Transitória").await?;
    let gone = create!(User::factory() {}).await?;
    let case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(contact),
        responsible_user_id: Some(gone.id),
    })
    .await?;
    let on = "2027-05-10";
    receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        account_id,
        Some(case.id),
        on,
        10_000,
    )
    .await?;
    app.travel_to("2027-05-17T15:00:00Z".parse::<Timestamp>()?);
    assert_eq!(client_funds::sweep_critical_tasks().await?, 1);
    let assignee = query!("SELECT assignee_id FROM tasks WHERE firm_id={firm.id} AND legal_case_id={case.id}")
        .scalar::<Option<i64>>()
        .await?;
    assert_eq!(assignee, Some(Some(admin.id)));
    Ok(())
}
