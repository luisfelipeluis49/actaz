use super::fee_retention::clause_authorization;
use super::*;

async fn case_fee_title_statement(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64, i64),
    receipt_id: i64,
    authorization_id: i64,
    title_id: i64,
) -> laravel::Result<i64> {
    let (holding, office, destination) = accounts;
    let receipt_ids = [receipt_id];
    let input = |fee_cents| client_funds::NewStatement {
        receipt_ids: &receipt_ids,
        fee_cents,
        fee_for: None,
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
    let over_balance = client_funds::create_statement_with_fee_titles(firm_id, input(1_001), &[title_id]).await;
    assert_eq!(over_balance.unwrap_err().status(), 422);
    client_funds::create_statement_with_fee_titles(firm_id, input(1_000), &[title_id]).await
}

async fn assert_title_and_event_settled(
    firm_id: i64,
    event_id: i64,
    title_id: i64,
    statement_id: i64,
) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm_id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    assert_eq!(
        query!("SELECT stage FROM case_fee_events WHERE firm_id={firm_id} AND id={event_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("receita_realizada")
    );
    assert_eq!(query!("SELECT count(*) FROM client_fund_statement_fee_settlements WHERE firm_id={firm_id} AND statement_id={statement_id} AND title_id={title_id}").scalar::<i64>().await?, Some(1));
    Ok(())
}

async fn reverse_fee_settlement(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    statement_id: i64,
    title_id: i64,
) -> laravel::Result<()> {
    let settlement_id = query!("SELECT settlement_id FROM client_fund_statement_fee_settlements WHERE firm_id={firm_id} AND statement_id={statement_id} AND title_id={title_id}")
        .scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))?;
    let blocked_undo = finance::undo_title_settlement(firm_id, settlement_id, member_id, admin.id, "2027-05-05").await;
    assert_eq!(blocked_undo.unwrap_err().status(), 422);
    client_funds::reverse_statement(
        firm_id,
        statement_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-05",
            reason: "Estorno da prestação",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

async fn assert_title_reopened(firm_id: i64, event_id: i64, title_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm_id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    assert_eq!(
        query!("SELECT stage FROM case_fee_events WHERE firm_id={firm_id} AND id={event_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("a_receber")
    );
    Ok(())
}

async fn transition_to_receivable(firm_id: i64, admin: &User, member_id: i64, event_id: i64) -> laravel::Result<()> {
    case_fees::transition_event(
        firm_id,
        event_id,
        "a_receber",
        "2027-05-02",
        "Título reconhecido",
        None,
        member_id,
        admin.id,
    )
    .await?;
    Ok(())
}

async fn recognized_fee_title(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
    case_id: i64,
) -> laravel::Result<(i64, i64)> {
    let event_id = case_fees::create_event(
        firm_id,
        case_fees::NewFeeEvent {
            case_id,
            agreement_id: None,
            kind: "contratual",
            amount_cents: 1_000,
            recognition_on: "2027-05-01",
            fee_target: Some("nenhum"),
            client_contact_id: Some(contact),
            opposing_contact_id: None,
            responsible_membership_id: None,
            evidence_reference: Some("Referência de reconhecimento"),
            membership_id: member_id,
            actor_id: admin.id,
        },
    )
    .await?;
    transition_to_receivable(firm_id, admin, member_id, event_id).await?;
    let title_id =
        query!("SELECT finance_title_id FROM case_fee_event_titles WHERE firm_id={firm_id} AND event_id={event_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    Ok((event_id, title_id))
}

async fn case_receipt_and_authorization(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    (contact, case_id): (i64, i64),
    holding: i64,
    fund: (&str, i64),
    authorization: (&str, &str),
) -> laravel::Result<(i64, i64)> {
    let (cleared_on, amount) = fund;
    let (description, clause) = authorization;
    let receipt_id = receipt(
        firm_id,
        admin,
        member_id,
        contact,
        holding,
        Some(case_id),
        cleared_on,
        amount,
    )
    .await?;
    let authorization_id =
        clause_authorization(firm_id, admin, member_id, contact, Some(case_id), description, clause).await?;
    Ok((receipt_id, authorization_id))
}

#[laravel::test]
async fn statement_fee_retention_settles_selected_case_fee_title_and_reversal_reopens_event(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente honorários vinculados").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let (event_id, title_id) = recognized_fee_title(firm.id, &admin, member_id, contact, legal_case.id).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia de teste").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let destination = account(firm.id, &admin, "banco", "Conta do cliente").await?;
    let (receipt_id, authorization_id) = case_receipt_and_authorization(
        firm.id,
        &admin,
        member_id,
        (contact, legal_case.id),
        holding,
        ("2027-05-03", 5_000),
        ("Contrato com retenção", "Autoriza retenção de honorários"),
    )
    .await?;
    let statement_id = case_fee_title_statement(
        firm.id,
        &admin,
        member_id,
        (holding, office, destination),
        receipt_id,
        authorization_id,
        title_id,
    )
    .await?;
    assert_title_and_event_settled(firm.id, event_id, title_id, statement_id).await?;
    reverse_fee_settlement(firm.id, &admin, member_id, statement_id, title_id).await?;
    assert_title_reopened(firm.id, event_id, title_id).await
}

async fn assert_invoice_title_links(
    firm_id: i64,
    contact: i64,
    case_id: i64,
    invoice_id: i64,
    title_id: i64,
) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT count(*) FROM finance_title_links WHERE firm_id={firm_id} AND title_id={title_id} AND contact_id={contact} AND legal_case_id IS NULL")
            .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(
        query!("SELECT count(*) FROM invoice_items ii JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id WHERE ii.firm_id={firm_id} AND ii.invoice_id={invoice_id} AND te.legal_case_id={case_id}")
            .scalar::<i64>().await?,
        Some(1)
    );
    Ok(())
}

async fn assert_case_statement_rules(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64, i64),
    receipt_id: i64,
    authorization_id: i64,
    title_id: i64,
) -> laravel::Result<()> {
    let (holding, office, destination) = accounts;
    let receipt_ids = [receipt_id];
    let input = || client_funds::NewStatement {
        receipt_ids: &receipt_ids,
        fee_cents: 1_000,
        fee_for: None,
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
    let free_standing = client_funds::create_statement_confirmed_free_standing(firm_id, input(), true).await;
    assert_eq!(free_standing.unwrap_err().status(), 422);
    let statement_id = client_funds::create_statement_with_fee_titles(firm_id, input(), &[title_id]).await?;
    assert_eq!(
        query!("SELECT count(*) FROM client_fund_statement_fee_settlements WHERE firm_id={firm_id} AND statement_id={statement_id} AND title_id={title_id}")
            .scalar::<i64>().await?,
        Some(1)
    );
    Ok(())
}

#[laravel::test]
async fn invoice_fee_title_without_direct_case_matches_the_receipt_case_for_retention(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente com fatura de processo").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let (invoice_id, title_id) = invoice_fee_title(firm.id, contact, legal_case.id, member_id, admin.id).await?;
    assert_invoice_title_links(firm.id, contact, legal_case.id, invoice_id, title_id).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia de fatura").await?;
    let office = account(firm.id, &admin, "banco", "Conta do escritório").await?;
    let destination = account(firm.id, &admin, "banco", "Conta do cliente").await?;
    let (receipt_id, authorization_id) = case_receipt_and_authorization(
        firm.id,
        &admin,
        member_id,
        (contact, legal_case.id),
        holding,
        ("2027-05-06", 3_000),
        ("Contrato fatura", "Autoriza a retenção."),
    )
    .await?;
    assert_case_statement_rules(
        firm.id,
        &admin,
        member_id,
        (holding, office, destination),
        receipt_id,
        authorization_id,
        title_id,
    )
    .await
}

async fn partial_retention_statement(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    accounts: (i64, i64, i64),
    receipt_id: i64,
    authorization_id: i64,
    title_id: i64,
) -> laravel::Result<i64> {
    let (holding, office, destination) = accounts;
    client_funds::create_statement_with_fee_titles(
        firm_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            fee_for: None,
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
    .await
}

async fn assert_charge_cancellation_queued(firm_id: i64, charge_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelamento_pendente")
    );
    assert!(query!("SELECT cancellation_next_attempt_at IS NOT NULL FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
        .scalar::<bool>().await?.unwrap_or(false));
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
    let (receipt_id, authorization_id) = case_receipt_and_authorization(
        firm.id,
        &admin,
        member_id,
        (contact, legal_case.id),
        holding,
        ("2027-05-06", 2_000),
        ("Contrato parcial", "Autoriza a retenção."),
    )
    .await?;
    let statement_id = partial_retention_statement(
        firm.id,
        &admin,
        member_id,
        (holding, office, destination),
        receipt_id,
        authorization_id,
        title_id,
    )
    .await?;
    assert!(statement_id > 0);
    assert_charge_cancellation_queued(firm.id, charge_id).await
}
