use super::*;

struct Ctx<'a> {
    firm_id: i64,
    admin: &'a User,
    member_id: i64,
    contact: i64,
    holding: i64,
    office: i64,
    destination: i64,
}

impl Ctx<'_> {
    async fn fund(&self, case_id: Option<i64>, cleared_on: &str, amount: i64) -> laravel::Result<i64> {
        receipt(
            self.firm_id,
            self.admin,
            self.member_id,
            self.contact,
            self.holding,
            case_id,
            cleared_on,
            amount,
        )
        .await
    }
}

async fn fee_agreement(
    c: &Ctx<'_>,
    case_id: i64,
    amount_cents: i64,
    reference: &str,
    date: &str,
    filed_on: &str,
    clause: &str,
) -> laravel::Result<i64> {
    case_fees::create_agreement(
        c.firm_id,
        case_fees::NewAgreement {
            case_id,
            client_contact_id: Some(c.contact),
            fee_kind: "contratual_fixo",
            amount_cents: Some(amount_cents),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some(reference),
            contract_reference_date: Some(date),
            contract_filed_on: Some(filed_on),
            retention_clause: Some(clause),
            effective_on: date,
            adds_to_previous: Some(false),
            membership_id: c.member_id,
            actor_id: c.admin.id,
        },
    )
    .await
}

async fn create_with_agreement(
    c: &Ctx<'_>,
    agreement_id: i64,
    receipt_ids: &[i64],
    transferred_on: &str,
    proof_reference: &str,
) -> laravel::Result<i64> {
    client_funds::create_statement_with_case_fee_agreement(
        c.firm_id,
        agreement_id,
        client_funds::NewStatement {
            receipt_ids,
            fee_cents: 1_000,
            fee_for: Some(client_funds::FeeFor {
                case_id: None,
                target: "nenhum",
            }),
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: c.holding,
            firm_account_id: c.office,
            destination_account_id: c.destination,
            transferred_on,
            proof_reference,
            created_by: c.member_id,
            audit_user_id: c.admin.id,
        },
    )
    .await
}

async fn create_with_agreement_and_titles(
    c: &Ctx<'_>,
    agreement_id: i64,
    receipt_ids: &[i64],
    transferred_on: &str,
    proof_reference: &str,
) -> laravel::Result<i64> {
    client_funds::create_statement_with_case_fee_agreement_and_titles(
        c.firm_id,
        agreement_id,
        client_funds::NewStatement {
            receipt_ids,
            fee_cents: 1_000,
            fee_for: Some(client_funds::FeeFor {
                case_id: None,
                target: "nenhum",
            }),
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: c.holding,
            firm_account_id: c.office,
            destination_account_id: c.destination,
            transferred_on,
            proof_reference,
            created_by: c.member_id,
            audit_user_id: c.admin.id,
        },
        &[],
        true,
    )
    .await
}

async fn assert_case_fee_mismatch_rejected(c: &Ctx<'_>, agreement_id: i64) -> laravel::Result<()> {
    let unrelated_case = create!(LegalCase::factory() { firm_id: c.firm_id, contact_id: Some(c.contact) }).await?;
    let unrelated_receipt = c.fund(Some(unrelated_case.id), "2027-05-10", 10_000).await?;
    let mismatched = create_with_agreement(
        c,
        agreement_id,
        &[unrelated_receipt],
        "2027-05-18",
        "TRF-case-fee-mismatch",
    )
    .await;
    assert!(mismatched.is_err());
    Ok(())
}

async fn assert_case_fee_basis_recorded(
    firm_id: i64,
    statement_id: i64,
    agreement_id: i64,
    receipt_id: i64,
) -> laravel::Result<()> {
    let item = client_funds::statement_items(firm_id, statement_id).await?.remove(0);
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
        query!("SELECT authorization_id,case_fee_agreement_id FROM client_fund_statement_items WHERE firm_id={firm_id} AND statement_id={statement_id}")
            .select_one_as::<(Option<i64>,Option<i64>)>().await?.unwrap(),
        (None, Some(agreement_id))
    );
    assert_eq!(
        query!("SELECT COALESCE(sum(e.amount_cents),0)::bigint FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm_id} AND c.code='honorarios_contratuais' AND e.direction='entrada'")
            .scalar::<i64>().await?,
        Some(1_000)
    );
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND action='finance.client_fund.statement.created' AND subject_id={statement_id}")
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

async fn seed_fee_agreements(c: &Ctx<'_>, case_id: i64) -> laravel::Result<i64> {
    let agreement_id = fee_agreement(
        c,
        case_id,
        1_000,
        "Contrato de honorários 42",
        "2027-05-01",
        "2027-05-02",
        "O cliente autoriza a retenção dos honorários previstos neste acordo.",
    )
    .await?;
    fee_agreement(
        c,
        case_id,
        1_200,
        "Aditivo de honorários 42",
        "2027-05-19",
        "2027-05-20",
        "O aditivo autoriza a retenção dos honorários atualizados.",
    )
    .await?;
    Ok(agreement_id)
}

#[laravel::test]
async fn case_fee_retention_clause_is_an_immutable_client_fund_authorization_basis(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente com acordo de honorários").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia honorários").await?;
    let office = account(firm.id, &admin, "banco", "Conta do escritório").await?;
    let destination = account(firm.id, &admin, "banco", "Conta do cliente").await?;
    let c = Ctx {
        firm_id: firm.id,
        admin: &admin,
        member_id,
        contact,
        holding,
        office,
        destination,
    };
    let agreement_id = seed_fee_agreements(&c, legal_case.id).await?;
    assert_case_fee_mismatch_rejected(&c, agreement_id).await?;
    let receipt_id = c.fund(Some(legal_case.id), "2027-05-11", 10_000).await?;
    let superseded =
        create_with_agreement(&c, agreement_id, &[receipt_id], "2027-05-20", "TRF-case-fee-superseded").await;
    assert!(superseded.is_err());
    let statement_id =
        create_with_agreement_and_titles(&c, agreement_id, &[receipt_id], "2027-05-18", "TRF-case-fee").await?;
    assert_case_fee_basis_recorded(firm.id, statement_id, agreement_id, receipt_id).await?;
    Ok(())
}

async fn assert_allocations_per_receiving_account(
    firm_id: i64,
    statement_id: i64,
    holding: i64,
    receipts: (i64, i64),
) -> laravel::Result<()> {
    let (one, two) = receipts;
    let allocations = query!(
        "SELECT i.receipt_id,i.gross_cents,e.account_id,e.amount_cents,e.direction
        FROM client_fund_statement_items i JOIN finance_entries e ON e.firm_id=i.firm_id AND e.id=i.payout_entry_id
        WHERE i.firm_id={firm_id} AND i.statement_id={statement_id} ORDER BY i.receipt_id"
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
    assert_eq!(query!("SELECT count(DISTINCT payout_entry_id) FROM client_fund_statement_items WHERE firm_id={firm_id} AND statement_id={statement_id}").scalar::<i64>().await?,Some(2));
    Ok(())
}

async fn assert_mixed_accounts_rejected(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64),
    receipt_ids: &[i64],
) -> laravel::Result<()> {
    let (holding, office) = accounts;
    let mixed = client_funds::create_statement(
        firm_id,
        client_funds::NewStatement {
            receipt_ids,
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
            fee_for: None,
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
    assert_allocations_per_receiving_account(firm.id, statement_id, holding, (one, two)).await?;
    let three = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-12", 1_000).await?;
    let four = receipt(firm.id, &admin, member_id, contact, other, None, "2027-05-13", 2_000).await?;
    assert_mixed_accounts_rejected(firm.id, &admin, member_id, (holding, office), &[three, four]).await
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
    let (first, second) = tokio::join!(
        race_statement(firm.id, &admin, member_id, (holding, office), &first_ids, "race-a"),
        race_statement(firm.id, &admin, member_id, (holding, office), &second_ids, "race-b"),
    );
    assert_ne!(first.is_ok(), second.is_ok());
    assert_single_allocation(firm.id, receipt_id).await
}

async fn race_statement(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64),
    receipt_ids: &[i64],
    proof_reference: &str,
) -> laravel::Result<i64> {
    client_funds::create_statement(
        firm_id,
        client_funds::NewStatement {
            receipt_ids,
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
            proof_reference,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await
}

async fn assert_single_allocation(firm_id: i64, receipt_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT count(*) FROM client_fund_statement_items WHERE firm_id={firm_id} AND receipt_id={receipt_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(query!("SELECT count(*) FROM finance_entries e JOIN client_fund_statement_items i ON i.firm_id=e.firm_id AND i.payout_entry_id=e.id WHERE i.firm_id={firm_id} AND i.receipt_id={receipt_id}").scalar::<i64>().await?,Some(1));
    assert_eq!(client_funds::client_fund_balances(firm_id).await?.len(), 0);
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
            fee_for: None,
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
    assert_mixed_clients_rejected(firm.id, &admin, member_id, (holding, office), &[a, b]).await
}

async fn assert_mixed_clients_rejected(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64),
    receipt_ids: &[i64],
) -> laravel::Result<()> {
    let (holding, office) = accounts;
    let mixed = client_funds::create_statement(
        firm_id,
        client_funds::NewStatement {
            receipt_ids,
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
            proof_reference: "P-2",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(mixed.is_err());
    Ok(())
}
