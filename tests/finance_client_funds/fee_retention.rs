use super::*;

pub(super) async fn clause_authorization(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
    case_id: Option<i64>,
    description: &str,
    clause: &str,
) -> laravel::Result<i64> {
    client_funds::create_fee_authorization(
        firm_id,
        contact,
        case_id,
        "clausula_contratual",
        description,
        Some(clause),
        None,
        member_id,
        admin.id,
    )
    .await
}

async fn assert_statement_needs_authorization(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64, i64),
    receipt_id: i64,
) -> laravel::Result<()> {
    let (holding, office, destination) = accounts;
    let blocked = client_funds::create_statement(
        firm_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            fee_for: None,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 500,
            tax_description: Some("IR retido"),
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-18",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(blocked.is_err());
    Ok(())
}

async fn revoked_clause_authorization(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
) -> laravel::Result<i64> {
    let authorization = clause_authorization(
        firm_id,
        admin,
        member_id,
        contact,
        None,
        "Contrato 12 § 4º",
        "Autoriza a retenção dos honorários contratados.",
    )
    .await?;
    client_funds::revoke_fee_authorization(firm_id, authorization, admin.id).await?;
    Ok(authorization)
}

async fn assert_revoked_authorization_blocks(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
    accounts: (i64, i64, i64),
    receipt_id: i64,
) -> laravel::Result<()> {
    let (holding, office, destination) = accounts;
    let authorization = revoked_clause_authorization(firm_id, admin, member_id, contact).await?;
    let revoked = client_funds::create_statement(
        firm_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            fee_for: None,
            authorization_id: Some(authorization),
            expense_ids: &[],
            tax_cents: 500,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-18",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(revoked.is_err());
    Ok(())
}

async fn assert_future_authorization_blocks(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
    accounts: (i64, i64, i64),
    receipt_id: i64,
) -> laravel::Result<()> {
    let (holding, office, destination) = accounts;
    let late_authorization = special_authorization(
        firm_id,
        admin,
        member_id,
        contact,
        "Autorização futura",
        Some("2027-05-19"),
    )
    .await?;
    let statement = client_funds::NewStatement {
        receipt_ids: &[receipt_id],
        fee_cents: 1_000,
        fee_for: None,
        authorization_id: Some(late_authorization),
        expense_ids: &[],
        tax_cents: 0,
        tax_description: None,
        holding_account_id: holding,
        firm_account_id: office,
        destination_account_id: destination,
        transferred_on: "2027-05-18",
        proof_reference: "TRF-late-auth",
        created_by: member_id,
        audit_user_id: admin.id,
    };
    assert!(client_funds::create_statement(firm_id, statement).await.is_err());
    Ok(())
}

async fn special_authorization(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
    description: &str,
    signed_on: Option<&str>,
) -> laravel::Result<i64> {
    client_funds::create_fee_authorization(
        firm_id,
        contact,
        None,
        "autorizacao_especial",
        description,
        None,
        signed_on,
        member_id,
        admin.id,
    )
    .await
}

async fn confirmed_retention_statement(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64, i64),
    receipt_id: i64,
    authorization: i64,
) -> laravel::Result<i64> {
    let (holding, office, destination) = accounts;
    client_funds::create_statement_confirmed_free_standing(
        firm_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            fee_for: None,
            authorization_id: Some(authorization),
            expense_ids: &[],
            tax_cents: 500,
            tax_description: Some("IR retido"),
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-18",
            created_by: member_id,
            audit_user_id: admin.id,
        },
        true,
    )
    .await
}

async fn assert_confirmed_retention_closes_balance(
    firm_id: i64,
    statement_id: i64,
    receipt_id: i64,
) -> laravel::Result<()> {
    let statement=query!("SELECT number,gross_cents,fees_cents,expenses_cents,tax_cents,net_cents FROM client_fund_statements WHERE firm_id={firm_id} AND id={statement_id}").select_one_as::<(i64,i64,i64,i64,i64,i64)>().await?.unwrap();
    assert_eq!(statement, (1, 10_000, 1_000, 0, 500, 8_500));
    let liability_out=query!("SELECT COALESCE(sum(e.amount_cents),0)::bigint FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm_id} AND c.code='valores_terceiros' AND e.direction='saida'").scalar::<i64>().await?.unwrap();
    assert_eq!(liability_out, 10_000);
    assert_eq!(query!("SELECT i.net_cents,n.amount_cents,f.amount_cents,t.amount_cents,fe.amount_cents FROM client_fund_statement_items i JOIN finance_entries n ON n.firm_id=i.firm_id AND n.id=i.payout_entry_id JOIN finance_entries f ON f.firm_id=i.firm_id AND f.id=i.fee_liability_entry_id JOIN finance_entries t ON t.firm_id=i.firm_id AND t.id=i.tax_liability_entry_id JOIN finance_entries fe ON fe.firm_id=i.firm_id AND fe.id=i.fee_entry_id WHERE i.firm_id={firm_id} AND i.statement_id={statement_id}")
        .select_one_as::<(i64,i64,i64,i64,i64)>().await?.unwrap(), (8_500,8_500,1_000,500,1_000));
    assert_eq!(query!("SELECT COALESCE(sum(e.amount_cents),0)::bigint FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm_id} AND c.code='honorarios_contratuais' AND e.direction='entrada'").scalar::<i64>().await?,Some(1_000));
    assert_eq!(client_funds::client_fund_balances(firm_id).await?.len(), 0);
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND action='finance.client_fund.statement.created' AND subject_id={statement_id}")
            .scalar::<serde_json::Value>().await?,
        Some(json!({"kind":"prestacao_contas","receipt_ids":[receipt_id],"expense_ids":[]}))
    );
    Ok(())
}

async fn assert_clause_statement_text(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64, i64),
    receipt_id: i64,
    authorization: i64,
) -> laravel::Result<()> {
    let (holding, office, destination) = accounts;
    let clause_statement = client_funds::create_statement_confirmed_free_standing(
        firm_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 100,
            fee_for: None,
            authorization_id: Some(authorization),
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-20",
            proof_reference: "TRF-clausula",
            created_by: member_id,
            audit_user_id: admin.id,
        },
        true,
    )
    .await?;
    assert_eq!(
        client_funds::statement_items(firm_id, clause_statement).await?[0]
            .authorization_clause
            .as_deref(),
        Some("O cliente autoriza a retenção dos honorários contratados.")
    );
    Ok(())
}

async fn assert_confirmed_statement_is_immutable(firm_id: i64, statement_id: i64) -> laravel::Result<()> {
    assert!(
        query!(
            "UPDATE client_fund_statements SET proof_reference_encrypted='edit' WHERE firm_id={firm_id} AND id={statement_id}"
        )
        .update()
        .await
        .is_err()
    );
    assert!(
        query!("DELETE FROM client_fund_statement_items WHERE firm_id={firm_id} AND statement_id={statement_id}")
            .delete()
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn fee_retention_requires_a_live_authorization_and_statement_closes_balance(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente da prestação").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let destination = account(firm.id, &admin, "banco", "Conta do cliente").await?;
    let accounts = (holding, office, destination);
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 10_000).await?;
    assert_statement_needs_authorization(firm.id, &admin, member_id, accounts, receipt_id).await?;
    assert_revoked_authorization_blocks(firm.id, &admin, member_id, contact, accounts, receipt_id).await?;
    assert_future_authorization_blocks(firm.id, &admin, member_id, contact, accounts, receipt_id).await?;
    let authorization = special_authorization(
        firm.id,
        &admin,
        member_id,
        contact,
        "Autorização assinada 2027-05-10",
        Some("2027-05-10"),
    )
    .await?;
    let statement_id =
        confirmed_retention_statement(firm.id, &admin, member_id, accounts, receipt_id, authorization).await?;
    assert_confirmed_retention_closes_balance(firm.id, statement_id, receipt_id).await?;
    let clause_receipt = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-19", 1_000).await?;
    let clause_auth = clause_authorization(
        firm.id,
        &admin,
        member_id,
        contact,
        None,
        "Contrato 13 cláusula 5",
        "O cliente autoriza a retenção dos honorários contratados.",
    )
    .await?;
    assert_clause_statement_text(firm.id, &admin, member_id, accounts, clause_receipt, clause_auth).await?;
    assert_confirmed_statement_is_immutable(firm.id, statement_id).await
}
