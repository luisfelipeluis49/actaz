use super::*;

#[laravel::test]
async fn received_payment_settles_once_with_a_separate_bank_fee_and_confirmed_is_not_settlement(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let provider_charge_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let token_header = token.as_str();
    let confirmed = json!({"id":"evt-confirmed","event":"PAYMENT_CONFIRMED","payment":{"id":provider_charge_id,"value":100.00,"currency":"BRL"}});
    payments::receive_webhook(
        &payments::authenticate_webhook(&public_id, token_header).await?,
        confirmed,
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("confirmado")
    );

    fake.charges.lock().unwrap()[0].status = "RECEIVED".into();
    fake.charges.lock().unwrap()[0].currency = "BRL".into();
    fake.charges.lock().unwrap()[0].net_cents = Some(9_950);
    fake.charges.lock().unwrap()[0].payment_id = Some("pay-received-1".into());
    fake.charges.lock().unwrap()[0].paid_on = Some("2027-01-20".into());
    let received = json!({"id":"evt-received","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"value":100.00,"currency":"BRL"}});
    payments::receive_webhook(
        &payments::authenticate_webhook(&public_id, token_header).await?,
        received.clone(),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    payments::receive_webhook(
        &payments::authenticate_webhook(&public_id, token_header).await?,
        received,
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;

    let inbox_result = query!("SELECT status,last_error_code FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-received'")
        .select_one_as::<(String, Option<String>)>()
        .await?
        .unwrap();
    assert_eq!(inbox_result.0, "processado", "webhook result: {:?}", inbox_result.1);
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(1));
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={charge_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(2)
    );
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm.id} AND s.charge_id={charge_id} AND s.kind='fee'").scalar::<i64>().await?, Some(50));
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-received'").scalar::<i64>().await?, Some(1));
    let settlement_id = query!("SELECT s.id FROM finance_title_settlements s JOIN finance_charge_settlements cs ON cs.firm_id=s.firm_id AND cs.entry_id=s.entry_id WHERE s.firm_id={firm.id} AND s.title_id={title_id} AND cs.kind='receipt'")
        .scalar::<i64>().await?.expect("provider title settlement");
    assert_eq!(
        finance::undo_title_settlement(firm.id, settlement_id, membership_id, admin.id, "2027-01-21")
            .await
            .unwrap_err()
            .status(),
        422
    );
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    Ok(())
}

#[laravel::test]
async fn received_cash_is_ignored_amount_mismatch_becomes_error_and_refund_creates_manual_review_task(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let provider_charge_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    payments::receive_webhook(
        &connection,
        json!({"id":"evt-cash","event":"PAYMENT_RECEIVED_IN_CASH","payment":{"id":"pay-unmapped"}}),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-cash'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("ignorado")
    );
    payments::receive_webhook(
        &connection,
        json!({"id":"evt-billing-cash","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"billingType":"RECEIVED_IN_CASH","value":100.00,"currency":"BRL"}}),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!(
            "SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-billing-cash'"
        )
        .scalar::<String>()
        .await?
        .as_deref(),
        Some("ignorado")
    );

    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    fake.charges.lock().unwrap()[0].status = "RECEIVED".into();
    fake.charges.lock().unwrap()[0].amount_cents = 10_000;
    fake.charges.lock().unwrap()[0].net_cents = Some(10_000);
    fake.charges.lock().unwrap()[0].payment_id = Some("pay-mismatch".into());
    fake.charges.lock().unwrap()[0].paid_on = Some("2027-01-20".into());
    payments::receive_webhook(&connection, json!({"id":"evt-mismatch","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"value":99.99,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-mismatch'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("erro")
    );
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );

    // A matching callback amount is still rejected if the provider re-fetch differs.
    fake.charges.lock().unwrap()[0].amount_cents = 9_999;
    payments::receive_webhook(&connection, json!({"id":"evt-provider-amount","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT last_error_code FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-provider-amount'").scalar::<String>().await?.as_deref(), Some("amount_mismatch"));
    fake.charges.lock().unwrap()[0].amount_cents = 10_000;
    fake.charges.lock().unwrap()[0].currency = "USD".into();
    payments::receive_webhook(&connection, json!({"id":"evt-provider-currency","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT last_error_code FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-provider-currency'").scalar::<String>().await?.as_deref(), Some("currency_mismatch"));
    fake.charges.lock().unwrap()[0].currency = "BRL".into();
    query!(
        "UPDATE finance_charges SET provider_charge_id={provider_charge_id} WHERE firm_id={firm.id} AND id={charge_id}"
    )
    .update()
    .await?;
    let wrong_id = "provider-id-not-matching".to_owned();
    query!("UPDATE finance_charges SET provider_charge_id={wrong_id} WHERE firm_id={firm.id} AND id={charge_id}")
        .update()
        .await?;
    payments::receive_webhook(&connection, json!({"id":"evt-provider-id","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"externalReference":format!("actaz-finance-charge-{charge_id}"),"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT last_error_code FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-provider-id'").scalar::<String>().await?.as_deref(), Some("amount_mismatch"));
    query!(
        "UPDATE finance_charges SET provider_charge_id={provider_charge_id} WHERE firm_id={firm.id} AND id={charge_id}"
    )
    .update()
    .await?;

    payments::receive_webhook(
        &connection,
        json!({"id":"evt-wrong-firm","event":"PAYMENT_RECEIVED","payment":{"id":"charge-from-another-firm","value":100.00,"currency":"BRL"}}),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!(
            "SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-wrong-firm'"
        )
        .scalar::<String>()
        .await?
        .as_deref(),
        Some("erro")
    );
    assert_eq!(
        query!("SELECT last_error_code FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-wrong-firm'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("wrong_firm")
    );

    payments::receive_webhook(
        &connection,
        json!({"id":"evt-refund","event":"PAYMENT_REFUNDED","payment":{"id":provider_charge_id}}),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("refundado")
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM tasks WHERE firm_id={firm.id} AND title='Revisar estorno de cobrança recebida'").scalar::<i64>().await?, Some(1));
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    for (event_id, event) in [
        ("evt-partial-refund", "PAYMENT_PARTIALLY_REFUNDED"),
        ("evt-chargeback", "PAYMENT_CHARGEBACK_REQUESTED"),
        ("evt-chargeback-dispute", "PAYMENT_CHARGEBACK_DISPUTE"),
    ] {
        payments::receive_webhook(
            &connection,
            json!({"id":event_id,"event":event,"payment":{"id":provider_charge_id}}),
        )
        .await?;
        payments::process_webhook_inbox(&fake, 50).await?;
    }
    payments::receive_webhook(&connection, json!({"id":"evt-partial-refund-duplicate","event":"PAYMENT_PARTIALLY_REFUNDED","payment":{"id":provider_charge_id}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT count(*)::bigint FROM payment_event_tasks WHERE firm_id={firm.id} AND charge_id={charge_id}")
            .scalar::<i64>()
            .await?,
        Some(4)
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM tasks WHERE firm_id={firm.id} AND title='Revisar estorno de cobrança recebida'").scalar::<i64>().await?, Some(4));
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_event_tasks WHERE firm_id={firm.id} AND charge_id={charge_id} AND task_kind='PAYMENT_PARTIALLY_REFUNDED'").scalar::<i64>().await?, Some(1));
    Ok(())
}

#[laravel::test]
async fn retryable_provider_errors_stop_after_eight_attempts_and_charge_props_never_expose_credentials(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, _) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let provider_charge_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, "").await;
    assert!(connection.is_err());
    let authenticated = query!("SELECT webhook_token_encrypted FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}").scalar::<Encrypted<String>>().await?.unwrap();
    payments::receive_webhook(&payments::authenticate_webhook(&public_id, authenticated.as_str()).await?, json!({"id":"evt-retry","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"value":100.00,"currency":"BRL"}})).await?;
    *fake.get_failures_remaining.lock().unwrap() = 8;
    for _ in 0..8 {
        payments::process_webhook_inbox(&fake, 50).await?;
        query!("UPDATE payment_webhook_inbox SET next_attempt_at=now() WHERE firm_id={firm.id} AND provider_event_id='evt-retry'").update().await?;
    }
    assert_eq!(
        query!("SELECT attempts FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-retry'")
            .scalar::<i16>()
            .await?,
        Some(8)
    );
    assert_eq!(
        query!("SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-retry'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("erro")
    );

    app.get(PAGE)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("Erp/Finance/Charges")
        .missing("connection.credentials_encrypted")
        .missing("connection.webhook_token_encrypted");
    Ok(())
}
