use super::*;

#[laravel::test]
async fn case_fee_retention_clause_is_an_immutable_client_fund_authorization_basis(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente com acordo de honorários").await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(contact),
    })
    .await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia honorários").await?;
    let office = account(firm.id, &admin, "banco", "Conta do escritório").await?;
    let destination = account(firm.id, &admin, "banco", "Conta do cliente").await?;
    let agreement_id = case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
            client_contact_id: Some(contact),
            fee_kind: "contratual_fixo",
            amount_cents: Some(1_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some("Contrato de honorários 42"),
            contract_reference_date: Some("2027-05-01"),
            contract_filed_on: Some("2027-05-02"),
            retention_clause: Some("O cliente autoriza a retenção dos honorários previstos neste acordo."),
            effective_on: "2027-05-01",
            membership_id: member_id,
            actor_id: admin.id,
        },
    )
    .await?;
    case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
            client_contact_id: Some(contact),
            fee_kind: "contratual_fixo",
            amount_cents: Some(1_200),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some("Aditivo de honorários 42"),
            contract_reference_date: Some("2027-05-19"),
            contract_filed_on: Some("2027-05-20"),
            retention_clause: Some("O aditivo autoriza a retenção dos honorários atualizados."),
            effective_on: "2027-05-19",
            membership_id: member_id,
            actor_id: admin.id,
        },
    )
    .await?;
    let unrelated_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(contact),
    })
    .await?;
    let unrelated_receipt = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(unrelated_case.id),
        "2027-05-10",
        10_000,
    )
    .await?;
    let mismatched = client_funds::create_statement_with_case_fee_agreement(
        firm.id,
        agreement_id,
        client_funds::NewStatement {
            receipt_ids: &[unrelated_receipt],
            fee_cents: 1_000,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-case-fee-mismatch",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(mismatched.is_err());

    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-11",
        10_000,
    )
    .await?;
    let superseded = client_funds::create_statement_with_case_fee_agreement(
        firm.id,
        agreement_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-20",
            proof_reference: "TRF-case-fee-superseded",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(superseded.is_err());
    let statement_id = client_funds::create_statement_with_case_fee_agreement_and_titles(
        firm.id,
        agreement_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-case-fee",
            created_by: member_id,
            audit_user_id: admin.id,
        },
        &[],
        true,
    )
    .await?;
    let item = client_funds::statement_items(firm.id, statement_id).await?.remove(0);
    assert_eq!(item.authorization_kind.as_deref(), Some("case_fee_agreement"));
    assert_eq!(
        item.authorization_reference.as_deref(),
        Some("Contrato de honorários 42")
    );
    assert_eq!(
        item.authorization_clause.as_deref(),
        Some("O cliente autoriza a retenção dos honorários previstos neste acordo.")
    );
    assert_eq!(item.authorization_signed_on.as_deref(), Some("2027-05-01"));
    assert_eq!(
        query!("SELECT authorization_id,case_fee_agreement_id FROM client_fund_statement_items WHERE firm_id={firm.id} AND statement_id={statement_id}")
            .select_one_as::<(Option<i64>,Option<i64>)>().await?.unwrap(),
        (None, Some(agreement_id))
    );
    assert_eq!(
        query!("SELECT COALESCE(sum(e.amount_cents),0)::bigint FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND c.code='honorarios_contratuais' AND e.direction='entrada'")
            .scalar::<i64>().await?,
        Some(1_000)
    );
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.client_fund.statement.created' AND subject_id={statement_id}")
            .scalar::<serde_json::Value>().await?,
        Some(json!({
            "kind":"prestacao_contas",
            "receipt_ids":[receipt_id],
            "expense_ids":[],
            "fee_basis_kind":"case_fee_agreement",
            "case_fee_agreement_id":agreement_id
        }))
    );
    Ok(())
}

#[laravel::test]
async fn statements_allocate_each_receipt_to_its_receiving_account_and_reject_mixed_accounts(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente de múltiplos recibos").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia um").await?;
    let other = account(firm.id, &admin, "banco", "Custódia dois").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let one = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 5_000).await?;
    let two = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-11", 7_000).await?;
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[one, two],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-multi",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let allocations = query!(
        "SELECT i.receipt_id,i.gross_cents,e.account_id,e.amount_cents,e.direction
        FROM client_fund_statement_items i JOIN finance_entries e ON e.firm_id=i.firm_id AND e.id=i.payout_entry_id
        WHERE i.firm_id={firm.id} AND i.statement_id={statement_id} ORDER BY i.receipt_id"
    )
    .select_as::<(i64, i64, i64, i64, String)>()
    .await?;
    assert_eq!(
        allocations,
        vec![
            (one, 5_000, holding, 5_000, "saida".to_owned()),
            (two, 7_000, holding, 7_000, "saida".to_owned())
        ]
    );
    assert_eq!(query!("SELECT count(DISTINCT payout_entry_id) FROM client_fund_statement_items WHERE firm_id={firm.id} AND statement_id={statement_id}").scalar::<i64>().await?,Some(2));

    let three = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-12", 1_000).await?;
    let four = receipt(firm.id, &admin, member_id, contact, other, None, "2027-05-13", 2_000).await?;
    let mixed = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[three, four],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-mixed",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert_eq!(mixed.unwrap_err().status(), 422);
    Ok(())
}

#[laravel::test]
async fn competing_statements_cannot_allocate_the_same_receipt_twice(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente concorrente").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 4_200).await?;
    let first_ids = [receipt_id];
    let second_ids = [receipt_id];
    let first_input = client_funds::NewStatement {
        receipt_ids: &first_ids,
        fee_cents: 0,
        authorization_id: None,
        expense_ids: &[],
        tax_cents: 0,
        tax_description: None,
        holding_account_id: holding,
        firm_account_id: office,
        destination_account_id: office,
        transferred_on: "2027-05-18",
        proof_reference: "race-a",
        created_by: member_id,
        audit_user_id: admin.id,
    };
    let second_input = client_funds::NewStatement {
        receipt_ids: &second_ids,
        fee_cents: 0,
        authorization_id: None,
        expense_ids: &[],
        tax_cents: 0,
        tax_description: None,
        holding_account_id: holding,
        firm_account_id: office,
        destination_account_id: office,
        transferred_on: "2027-05-18",
        proof_reference: "race-b",
        created_by: member_id,
        audit_user_id: admin.id,
    };
    let (first, second) = tokio::join!(
        client_funds::create_statement(firm.id, first_input),
        client_funds::create_statement(firm.id, second_input),
    );
    assert_ne!(first.is_ok(), second.is_ok());
    assert_eq!(
        query!("SELECT count(*) FROM client_fund_statement_items WHERE firm_id={firm.id} AND receipt_id={receipt_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(query!("SELECT count(*) FROM finance_entries e JOIN client_fund_statement_items i ON i.firm_id=e.firm_id AND i.payout_entry_id=e.id WHERE i.firm_id={firm.id} AND i.receipt_id={receipt_id}").scalar::<i64>().await?,Some(1));
    assert_eq!(client_funds::client_fund_balances(firm.id).await?.len(), 0);
    Ok(())
}

#[laravel::test]
async fn negative_net_and_mixed_clients_are_rejected(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let first = client(firm.id, "Cliente um").await?;
    let second = client(firm.id, "Cliente dois").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let a = receipt(firm.id, &admin, member_id, first, holding, None, "2027-05-10", 1_000).await?;
    let b = receipt(firm.id, &admin, member_id, second, holding, None, "2027-05-10", 1_000).await?;
    let negative = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[a],
            fee_cents: 2_000,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "P-1",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(negative.is_err());
    let mixed = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[a, b],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "P-2",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(mixed.is_err());
    Ok(())
}
