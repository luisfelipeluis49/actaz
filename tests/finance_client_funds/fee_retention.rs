use super::*;

#[laravel::test]
async fn fee_retention_requires_a_live_authorization_and_statement_closes_balance(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente da prestação").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let destination = account(firm.id, &admin, "banco", "Conta do cliente").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 10_000).await?;
    let blocked = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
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
    let authorization = client_funds::create_fee_authorization(
        firm.id,
        contact,
        None,
        "clausula_contratual",
        "Contrato 12 § 4º",
        Some("Autoriza a retenção dos honorários contratados."),
        None,
        member_id,
        admin.id,
    )
    .await?;
    client_funds::revoke_fee_authorization(firm.id, authorization, admin.id).await?;
    let revoked = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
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
    let late_authorization = client_funds::create_fee_authorization(
        firm.id,
        contact,
        None,
        "autorizacao_especial",
        "Autorização futura",
        None,
        Some("2027-05-19"),
        member_id,
        admin.id,
    )
    .await?;
    let late_statement = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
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
        },
    )
    .await;
    assert!(late_statement.is_err());
    let authorization = client_funds::create_fee_authorization(
        firm.id,
        contact,
        None,
        "autorizacao_especial",
        "Autorização assinada 2027-05-10",
        None,
        Some("2027-05-10"),
        member_id,
        admin.id,
    )
    .await?;
    let statement_id = client_funds::create_statement_confirmed_free_standing(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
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
    .await?;
    let statement=query!("SELECT number,gross_cents,fees_cents,expenses_cents,tax_cents,net_cents FROM client_fund_statements WHERE firm_id={firm.id} AND id={statement_id}").select_one_as::<(i64,i64,i64,i64,i64,i64)>().await?.unwrap();
    assert_eq!(statement, (1, 10_000, 1_000, 0, 500, 8_500));
    let liability_out=query!("SELECT COALESCE(sum(e.amount_cents),0)::bigint FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND c.code='valores_terceiros' AND e.direction='saida'").scalar::<i64>().await?.unwrap();
    assert_eq!(liability_out, 10_000);
    assert_eq!(query!("SELECT i.net_cents,n.amount_cents,f.amount_cents,t.amount_cents,fe.amount_cents FROM client_fund_statement_items i JOIN finance_entries n ON n.firm_id=i.firm_id AND n.id=i.payout_entry_id JOIN finance_entries f ON f.firm_id=i.firm_id AND f.id=i.fee_liability_entry_id JOIN finance_entries t ON t.firm_id=i.firm_id AND t.id=i.tax_liability_entry_id JOIN finance_entries fe ON fe.firm_id=i.firm_id AND fe.id=i.fee_entry_id WHERE i.firm_id={firm.id} AND i.statement_id={statement_id}")
        .select_one_as::<(i64,i64,i64,i64,i64)>().await?.unwrap(), (8_500,8_500,1_000,500,1_000));
    assert_eq!(query!("SELECT COALESCE(sum(e.amount_cents),0)::bigint FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND c.code='honorarios_contratuais' AND e.direction='entrada'").scalar::<i64>().await?,Some(1_000));
    assert_eq!(client_funds::client_fund_balances(firm.id).await?.len(), 0);
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.client_fund.statement.created' AND subject_id={statement_id}")
            .scalar::<serde_json::Value>().await?,
        Some(json!({"kind":"prestacao_contas","receipt_ids":[receipt_id],"expense_ids":[]}))
    );
    let clause_receipt = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-19", 1_000).await?;
    let clause_authorization = client_funds::create_fee_authorization(
        firm.id,
        contact,
        None,
        "clausula_contratual",
        "Contrato 13 cláusula 5",
        Some("O cliente autoriza a retenção dos honorários contratados."),
        None,
        member_id,
        admin.id,
    )
    .await?;
    let clause_statement = client_funds::create_statement_confirmed_free_standing(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[clause_receipt],
            fee_cents: 100,
            authorization_id: Some(clause_authorization),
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
        client_funds::statement_items(firm.id, clause_statement).await?[0]
            .authorization_clause
            .as_deref(),
        Some("O cliente autoriza a retenção dos honorários contratados.")
    );
    assert!(
        query!(
            "UPDATE client_fund_statements SET proof_reference_encrypted='edit' WHERE firm_id={firm.id} AND id={statement_id}"
        )
        .update()
        .await
        .is_err()
    );
    assert!(
        query!("DELETE FROM client_fund_statement_items WHERE firm_id={firm.id} AND statement_id={statement_id}")
            .delete()
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn statement_fee_retention_settles_selected_case_fee_title_and_reversal_reopens_event(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente honorários vinculados").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let event_id = case_fees::create_event(
        firm.id,
        case_fees::NewFeeEvent {
            case_id: legal_case.id,
            agreement_id: None,
            kind: "contratual",
            amount_cents: 1_000,
            recognition_on: "2027-05-01",
            client_contact_id: Some(contact),
            opposing_contact_id: None,
            responsible_membership_id: None,
            evidence_reference: Some("Referência de reconhecimento"),
            membership_id: member_id,
            actor_id: admin.id,
        },
    )
    .await?;
    case_fees::transition_event(
        firm.id,
        event_id,
        "a_receber",
        "2027-05-02",
        "Título reconhecido",
        None,
        member_id,
        admin.id,
    )
    .await?;
    let title_id =
        query!("SELECT finance_title_id FROM case_fee_event_titles WHERE firm_id={firm.id} AND event_id={event_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia de teste").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let destination = account(firm.id, &admin, "banco", "Conta do cliente").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-03",
        5_000,
    )
    .await?;
    let authorization_id = client_funds::create_fee_authorization(
        firm.id,
        contact,
        Some(legal_case.id),
        "clausula_contratual",
        "Contrato com retenção",
        Some("Autoriza retenção de honorários"),
        None,
        member_id,
        admin.id,
    )
    .await?;
    let receipt_ids = [receipt_id];
    let input = |fee_cents| client_funds::NewStatement {
        receipt_ids: &receipt_ids,
        fee_cents,
        authorization_id: Some(authorization_id),
        expense_ids: &[],
        tax_cents: 0,
        tax_description: None,
        holding_account_id: holding,
        firm_account_id: office,
        destination_account_id: destination,
        transferred_on: "2027-05-04",
        proof_reference: "TRF fee title",
        created_by: member_id,
        audit_user_id: admin.id,
    };
    let over_balance = client_funds::create_statement_with_fee_titles(firm.id, input(1_001), &[title_id]).await;
    assert_eq!(over_balance.unwrap_err().status(), 422);
    let statement_id = client_funds::create_statement_with_fee_titles(firm.id, input(1_000), &[title_id]).await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    assert_eq!(
        query!("SELECT stage FROM case_fee_events WHERE firm_id={firm.id} AND id={event_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("receita_realizada")
    );
    assert_eq!(query!("SELECT count(*) FROM client_fund_statement_fee_settlements WHERE firm_id={firm.id} AND statement_id={statement_id} AND title_id={title_id}").scalar::<i64>().await?, Some(1));
    let settlement_id = query!("SELECT settlement_id FROM client_fund_statement_fee_settlements WHERE firm_id={firm.id} AND statement_id={statement_id} AND title_id={title_id}")
        .scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))?;
    let blocked_undo = finance::undo_title_settlement(firm.id, settlement_id, member_id, admin.id, "2027-05-05").await;
    assert_eq!(blocked_undo.unwrap_err().status(), 422);
    client_funds::reverse_statement(
        firm.id,
        statement_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-05",
            reason: "Estorno da prestação",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    assert_eq!(
        query!("SELECT stage FROM case_fee_events WHERE firm_id={firm.id} AND id={event_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("a_receber")
    );
    Ok(())
}

#[laravel::test]
async fn invoice_fee_title_without_direct_case_matches_the_receipt_case_for_retention(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente com fatura de processo").await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(contact),
    })
    .await?;
    let (invoice_id, title_id) = invoice_fee_title(firm.id, contact, legal_case.id, member_id, admin.id).await?;
    assert_eq!(
        query!("SELECT count(*) FROM finance_title_links WHERE firm_id={firm.id} AND title_id={title_id} AND contact_id={contact} AND legal_case_id IS NULL")
            .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(
        query!("SELECT count(*) FROM invoice_items ii JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id WHERE ii.firm_id={firm.id} AND ii.invoice_id={invoice_id} AND te.legal_case_id={legal_case.id}")
            .scalar::<i64>().await?,
        Some(1)
    );
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia de fatura").await?;
    let office = account(firm.id, &admin, "banco", "Conta do escritório").await?;
    let destination = account(firm.id, &admin, "banco", "Conta do cliente").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-06",
        3_000,
    )
    .await?;
    let authorization_id = client_funds::create_fee_authorization(
        firm.id,
        contact,
        Some(legal_case.id),
        "clausula_contratual",
        "Contrato fatura",
        Some("Autoriza a retenção."),
        None,
        member_id,
        admin.id,
    )
    .await?;
    let receipt_ids = [receipt_id];
    let input = || client_funds::NewStatement {
        receipt_ids: &receipt_ids,
        fee_cents: 1_000,
        authorization_id: Some(authorization_id),
        expense_ids: &[],
        tax_cents: 0,
        tax_description: None,
        holding_account_id: holding,
        firm_account_id: office,
        destination_account_id: destination,
        transferred_on: "2027-05-07",
        proof_reference: "TRF-fatura-caso",
        created_by: member_id,
        audit_user_id: admin.id,
    };
    let free_standing = client_funds::create_statement_confirmed_free_standing(firm.id, input(), true).await;
    assert_eq!(free_standing.unwrap_err().status(), 422);
    let statement_id = client_funds::create_statement_with_fee_titles(firm.id, input(), &[title_id]).await?;
    assert_eq!(
        query!("SELECT count(*) FROM client_fund_statement_fee_settlements WHERE firm_id={firm.id} AND statement_id={statement_id} AND title_id={title_id}")
            .scalar::<i64>().await?,
        Some(1)
    );
    Ok(())
}

#[laravel::test]
async fn partial_statement_retention_queues_live_provider_charge_cancellation(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente com cobrança parcial").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let (_, title_id) = invoice_fee_title(firm.id, contact, legal_case.id, member_id, admin.id).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia parcial").await?;
    let office = account(firm.id, &admin, "banco", "Conta de cobrança").await?;
    let destination = account(firm.id, &admin, "banco", "Conta de repasse").await?;
    connect_test_payment_provider(firm.id, office, member_id, admin.id, contact).await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-06-01", &fake, admin.id).await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-06",
        2_000,
    )
    .await?;
    let authorization_id = client_funds::create_fee_authorization(
        firm.id,
        contact,
        Some(legal_case.id),
        "clausula_contratual",
        "Contrato parcial",
        Some("Autoriza a retenção."),
        None,
        member_id,
        admin.id,
    )
    .await?;
    let statement_id = client_funds::create_statement_with_fee_titles(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            authorization_id: Some(authorization_id),
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-07",
            proof_reference: "TRF-parcial",
            created_by: member_id,
            audit_user_id: admin.id,
        },
        &[title_id],
    )
    .await?;
    assert!(statement_id > 0);
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelamento_pendente")
    );
    assert!(query!("SELECT cancellation_next_attempt_at IS NOT NULL FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
        .scalar::<bool>().await?.unwrap_or(false));
    Ok(())
}
