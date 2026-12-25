use super::*;

async fn assert_confirmed_not_settled(fx: &PixFixture) -> laravel::Result<()> {
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={fx.firm_id} AND title_id={fx.title_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={fx.firm_id} AND id={fx.charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("confirmado")
    );
    Ok(())
}

async fn assert_received_settled(fx: &PixFixture) -> laravel::Result<()> {
    let inbox_result = query!("SELECT status,last_error_code FROM payment_webhook_inbox WHERE firm_id={fx.firm_id} AND provider_event_id='evt-received'")
        .select_one_as::<(String, Option<String>)>()
        .await?
        .unwrap();
    assert_eq!(inbox_result.0, "processado", "webhook result: {:?}", inbox_result.1);
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={fx.firm_id} AND title_id={fx.title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(1));
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={fx.firm_id} AND charge_id={fx.charge_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(2)
    );
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={fx.firm_id} AND s.charge_id={fx.charge_id} AND s.kind='fee'").scalar::<i64>().await?, Some(50));
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_webhook_inbox WHERE firm_id={fx.firm_id} AND provider_event_id='evt-received'").scalar::<i64>().await?, Some(1));
    Ok(())
}

async fn assert_undo_blocked(firm_id: i64, admin: &User, membership_id: i64, title_id: i64) -> laravel::Result<()> {
    let settlement_id = query!("SELECT s.id FROM finance_title_settlements s JOIN finance_charge_settlements cs ON cs.firm_id=s.firm_id AND cs.entry_id=s.entry_id WHERE s.firm_id={firm_id} AND s.title_id={title_id} AND cs.kind='receipt'")
        .scalar::<i64>().await?.expect("provider title settlement");
    assert_eq!(
        finance::undo_title_settlement(firm_id, settlement_id, membership_id, admin.id, "2027-01-21")
            .await
            .unwrap_err()
            .status(),
        422
    );
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm_id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    Ok(())
}

#[laravel::test]
async fn received_payment_settles_once_with_a_separate_bank_fee_and_confirmed_is_not_settlement(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let fake = payments::FakeProvider::default();
    let contact = payer(firm.id).await?;
    let fx = pix_fixture(firm.id, &admin, membership_id, contact.id, &fake, true).await?;
    let confirmed = json!({"id":"evt-confirmed","event":"PAYMENT_CONFIRMED","payment":{"id":fx.provider_charge_id,"value":100.00,"currency":"BRL"}});
    deliver(&fx, &fake, confirmed).await?;
    assert_confirmed_not_settled(&fx).await?;

    fake.charges.lock().unwrap()[0].status = "RECEIVED".into();
    fake.charges.lock().unwrap()[0].currency = "BRL".into();
    fake.charges.lock().unwrap()[0].net_cents = Some(9_950);
    fake.charges.lock().unwrap()[0].payment_id = Some("pay-received-1".into());
    fake.charges.lock().unwrap()[0].paid_on = Some("2027-01-20".into());
    let received = json!({"id":"evt-received","event":"PAYMENT_RECEIVED","payment":{"id":fx.provider_charge_id,"value":100.00,"currency":"BRL"}});
    deliver(&fx, &fake, received.clone()).await?;
    deliver(&fx, &fake, received).await?;
    assert_received_settled(&fx).await?;
    let told = query!("SELECT count(provider_paid_on) FROM finance_charge_settlements WHERE firm_id={fx.firm_id}");
    assert_eq!(told.scalar::<i64>().await?, Some(0), "booked on its own day");
    assert_undo_blocked(firm.id, &admin, membership_id, fx.title_id).await
}

async fn assert_cash_webhooks_ignored(fx: &PixFixture, fake: &payments::FakeProvider) -> laravel::Result<()> {
    deliver(
        fx,
        fake,
        json!({"id":"evt-cash","event":"PAYMENT_RECEIVED_IN_CASH","payment":{"id":"pay-unmapped"}}),
    )
    .await?;
    assert_eq!(
        query!("SELECT status FROM payment_webhook_inbox WHERE firm_id={fx.firm_id} AND provider_event_id='evt-cash'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("ignorado")
    );
    deliver(
        fx,
        fake,
        json!({"id":"evt-billing-cash","event":"PAYMENT_RECEIVED","payment":{"id":fx.provider_charge_id,"billingType":"RECEIVED_IN_CASH","value":100.00,"currency":"BRL"}}),
    )
    .await?;
    assert_eq!(
        query!(
            "SELECT status FROM payment_webhook_inbox WHERE firm_id={fx.firm_id} AND provider_event_id='evt-billing-cash'"
        )
        .scalar::<String>()
        .await?
        .as_deref(),
        Some("ignorado")
    );
    Ok(())
}

async fn assert_amount_mismatch_rejected(fx: &PixFixture, fake: &payments::FakeProvider) -> laravel::Result<()> {
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={fx.firm_id} AND id={fx.connection_id}"
    )
    .update()
    .await?;
    fake.charges.lock().unwrap()[0].status = "RECEIVED".into();
    fake.charges.lock().unwrap()[0].amount_cents = 10_000;
    fake.charges.lock().unwrap()[0].net_cents = Some(10_000);
    fake.charges.lock().unwrap()[0].payment_id = Some("pay-mismatch".into());
    fake.charges.lock().unwrap()[0].paid_on = Some("2027-01-20".into());
    deliver(fx, fake, json!({"id":"evt-mismatch","event":"PAYMENT_RECEIVED","payment":{"id":fx.provider_charge_id,"value":99.99,"currency":"BRL"}})).await?;
    assert_eq!(
        query!(
            "SELECT status FROM payment_webhook_inbox WHERE firm_id={fx.firm_id} AND provider_event_id='evt-mismatch'"
        )
        .scalar::<String>()
        .await?
        .as_deref(),
        Some("erro")
    );
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={fx.firm_id} AND title_id={fx.title_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    Ok(())
}

async fn assert_provider_refetch_rejected(fx: &PixFixture, fake: &payments::FakeProvider) -> laravel::Result<()> {
    // A matching callback amount is still rejected if the provider re-fetch differs.
    fake.charges.lock().unwrap()[0].amount_cents = 9_999;
    deliver(fx, fake, json!({"id":"evt-provider-amount","event":"PAYMENT_RECEIVED","payment":{"id":fx.provider_charge_id,"value":100.00,"currency":"BRL"}})).await?;
    assert_eq!(query!("SELECT last_error_code FROM payment_webhook_inbox WHERE firm_id={fx.firm_id} AND provider_event_id='evt-provider-amount'").scalar::<String>().await?.as_deref(), Some("amount_mismatch"));
    fake.charges.lock().unwrap()[0].amount_cents = 10_000;
    fake.charges.lock().unwrap()[0].currency = "USD".into();
    deliver(fx, fake, json!({"id":"evt-provider-currency","event":"PAYMENT_RECEIVED","payment":{"id":fx.provider_charge_id,"value":100.00,"currency":"BRL"}})).await?;
    assert_eq!(query!("SELECT last_error_code FROM payment_webhook_inbox WHERE firm_id={fx.firm_id} AND provider_event_id='evt-provider-currency'").scalar::<String>().await?.as_deref(), Some("currency_mismatch"));
    fake.charges.lock().unwrap()[0].currency = "BRL".into();
    Ok(())
}

async fn assert_provider_id_mismatch_rejected(fx: &PixFixture, fake: &payments::FakeProvider) -> laravel::Result<()> {
    query!(
        "UPDATE finance_charges SET provider_charge_id={fx.provider_charge_id} WHERE firm_id={fx.firm_id} AND id={fx.charge_id}"
    )
    .update()
    .await?;
    let wrong_id = "provider-id-not-matching".to_owned();
    query!("UPDATE finance_charges SET provider_charge_id={wrong_id} WHERE firm_id={fx.firm_id} AND id={fx.charge_id}")
        .update()
        .await?;
    deliver(fx, fake, json!({"id":"evt-provider-id","event":"PAYMENT_RECEIVED","payment":{"id":fx.provider_charge_id,"externalReference":format!("actaz-finance-charge-{}", fx.charge_id),"value":100.00,"currency":"BRL"}})).await?;
    assert_eq!(query!("SELECT last_error_code FROM payment_webhook_inbox WHERE firm_id={fx.firm_id} AND provider_event_id='evt-provider-id'").scalar::<String>().await?.as_deref(), Some("amount_mismatch"));
    query!(
        "UPDATE finance_charges SET provider_charge_id={fx.provider_charge_id} WHERE firm_id={fx.firm_id} AND id={fx.charge_id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn assert_wrong_firm_rejected(fx: &PixFixture, fake: &payments::FakeProvider) -> laravel::Result<()> {
    deliver(
        fx,
        fake,
        json!({"id":"evt-wrong-firm","event":"PAYMENT_RECEIVED","payment":{"id":"charge-from-another-firm","value":100.00,"currency":"BRL"}}),
    )
    .await?;
    assert_eq!(
        query!(
            "SELECT status FROM payment_webhook_inbox WHERE firm_id={fx.firm_id} AND provider_event_id='evt-wrong-firm'"
        )
        .scalar::<String>()
        .await?
        .as_deref(),
        Some("erro")
    );
    assert_eq!(
        query!("SELECT last_error_code FROM payment_webhook_inbox WHERE firm_id={fx.firm_id} AND provider_event_id='evt-wrong-firm'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("wrong_firm")
    );
    Ok(())
}

async fn assert_refund_creates_review_task(fx: &PixFixture, fake: &payments::FakeProvider) -> laravel::Result<()> {
    deliver(
        fx,
        fake,
        json!({"id":"evt-refund","event":"PAYMENT_REFUNDED","payment":{"id":fx.provider_charge_id}}),
    )
    .await?;
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={fx.firm_id} AND id={fx.charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("refundado")
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM tasks WHERE firm_id={fx.firm_id} AND title='Revisar estorno de cobrança recebida'").scalar::<i64>().await?, Some(1));
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={fx.firm_id} AND title_id={fx.title_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    Ok(())
}

async fn assert_partial_events_deduplicated(fx: &PixFixture, fake: &payments::FakeProvider) -> laravel::Result<()> {
    for (event_id, event) in [
        ("evt-partial-refund", "PAYMENT_PARTIALLY_REFUNDED"),
        ("evt-chargeback", "PAYMENT_CHARGEBACK_REQUESTED"),
        ("evt-chargeback-dispute", "PAYMENT_CHARGEBACK_DISPUTE"),
    ] {
        deliver(
            fx,
            fake,
            json!({"id":event_id,"event":event,"payment":{"id":fx.provider_charge_id}}),
        )
        .await?;
    }
    deliver(fx, fake, json!({"id":"evt-partial-refund-duplicate","event":"PAYMENT_PARTIALLY_REFUNDED","payment":{"id":fx.provider_charge_id}})).await?;
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM payment_event_tasks WHERE firm_id={fx.firm_id} AND charge_id={fx.charge_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(4)
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM tasks WHERE firm_id={fx.firm_id} AND title='Revisar estorno de cobrança recebida'").scalar::<i64>().await?, Some(4));
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_event_tasks WHERE firm_id={fx.firm_id} AND charge_id={fx.charge_id} AND task_kind='PAYMENT_PARTIALLY_REFUNDED'").scalar::<i64>().await?, Some(1));
    Ok(())
}

#[laravel::test]
async fn received_cash_is_ignored_amount_mismatch_becomes_error_and_refund_creates_manual_review_task(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let fake = payments::FakeProvider::default();
    let contact = payer(firm.id).await?;
    let fx = pix_fixture(firm.id, &admin, membership_id, contact.id, &fake, false).await?;
    assert_cash_webhooks_ignored(&fx, &fake).await?;
    assert_amount_mismatch_rejected(&fx, &fake).await?;
    assert_provider_refetch_rejected(&fx, &fake).await?;
    assert_provider_id_mismatch_rejected(&fx, &fake).await?;
    assert_wrong_firm_rejected(&fx, &fake).await?;
    assert_refund_creates_review_task(&fx, &fake).await?;
    assert_partial_events_deduplicated(&fx, &fake).await
}

#[laravel::test]
async fn retryable_provider_errors_stop_after_eight_attempts_and_charge_props_never_expose_credentials(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let fake = payments::FakeProvider::default();
    let contact = payer(firm.id).await?;
    let fx = pix_fixture(firm.id, &admin, membership_id, contact.id, &fake, true).await?;
    let connection = payments::authenticate_webhook(&fx.public_id, "").await;
    assert!(connection.is_err());
    let authenticated = query!("SELECT webhook_token_encrypted FROM payment_provider_connections WHERE firm_id={firm.id} AND id={fx.connection_id}").scalar::<Encrypted<String>>().await?.unwrap();
    payments::receive_webhook(&payments::authenticate_webhook(&fx.public_id, authenticated.as_str()).await?, json!({"id":"evt-retry","event":"PAYMENT_RECEIVED","payment":{"id":fx.provider_charge_id,"value":100.00,"currency":"BRL"}})).await?;
    *fake.get_failures_remaining.lock().unwrap() = 8;
    for _ in 0..8 {
        payments::process_webhook_inbox(&fake, 50).await?;
        query!("UPDATE payment_webhook_inbox SET next_attempt_at=now() WHERE firm_id={firm.id} AND provider_event_id='evt-retry'").update().await?;
    }
    assert_retry_exhausted(firm.id).await?;

    app.get(PAGE)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("Erp/Finance/Charges")
        .missing("connection.credentials_encrypted")
        .missing("connection.webhook_token_encrypted");
    Ok(())
}

async fn assert_retry_exhausted(firm_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT attempts FROM payment_webhook_inbox WHERE firm_id={firm_id} AND provider_event_id='evt-retry'")
            .scalar::<i16>()
            .await?,
        Some(8)
    );
    assert_eq!(
        query!("SELECT status FROM payment_webhook_inbox WHERE firm_id={firm_id} AND provider_event_id='evt-retry'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("erro")
    );
    Ok(())
}

/// A payment of a month that was closed meanwhile is booked today: the queue of the firm must not stop (#519).
#[laravel::test]
async fn a_payment_of_a_closed_month_is_booked_in_the_open_one(app: Application) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let fake = payments::FakeProvider::default();
    let contact = payer(firm.id).await?;
    let fx = pix_fixture(firm.id, &admin, membership_id, contact.id, &fake, true).await?;
    app.travel_to("2027-02-10T15:00:00Z".parse::<laravel::time::Timestamp>()?);
    let january = date(2027, 1, 1);
    let seen = month_closing::review(firm.id, january).await?.digest;
    month_closing::close(firm.id, admin.id, january, &seen).await?;

    mark_provider_paid(&fake, &fx.provider_charge_id, "pay-received-1", 9_950);
    let received = json!({"id":"evt-received","event":"PAYMENT_RECEIVED","payment":{"id":fx.provider_charge_id,"value":100.00,"currency":"BRL"}});
    deliver(&fx, &fake, received).await?;
    assert_received_settled(&fx).await?;
    let booked = query!(
        "SELECT s.kind,e.occurred_on::text,e.corrects_month::text,s.provider_paid_on::text
        FROM finance_charge_settlements s JOIN finance_entries e ON e.firm_id=s.firm_id AND e.id=s.entry_id
        WHERE s.firm_id={firm.id} ORDER BY s.kind"
    )
    .select_as::<(String, String, Option<String>, Option<String>)>()
    .await?;
    let day = || ("2027-02-10".to_owned(), Some("2027-01-20".to_owned()));
    let fee = ("fee".to_owned(), day().0, Some("2027-01-01".to_owned()), day().1);
    assert_eq!(booked[0], fee);
    assert_eq!((&booked[1].1, &booked[1].3), (&day().0, &day().1));
    assert_eq!(
        month_closing::review(firm.id, january).await?.digest,
        seen,
        "January stays"
    );
    assert_real_day_is_shown(&fx, admin.id).await?;
    assert_line_finds_the_payment(&fx, (membership_id, admin.id), "2027-01-20").await
}

/// The history of the title and the export for the accountant have the day that the client paid.
async fn assert_real_day_is_shown(fx: &PixFixture, user: i64) -> laravel::Result<()> {
    let settlements = finance::title_settlements(fx.firm_id, "receber").await?;
    let paid = settlements
        .iter()
        .find(|row| row.title_id == fx.title_id)
        .expect("the payment");
    assert_eq!(
        (paid.paid_on.as_str(), paid.provider_paid_on.as_deref()),
        ("2027-02-10", Some("2027-01-20"))
    );
    let csv = finance_books::accountant_csv(fx.firm_id, user, "settlements", "2027-02", "2027-02").await?;
    assert!(
        csv.lines().next().unwrap().ends_with(",data_pagamento_provedor"),
        "{csv}"
    );
    assert!(
        csv.contains(",2027-02-10,") && csv.contains(",false,2027-01-20\r\n"),
        "{csv}"
    );
    Ok(())
}

/// The statement has the money on the day that the client paid, not on the day it was booked.
async fn assert_line_finds_the_payment(fx: &PixFixture, (member, user): (i64, i64), day: &str) -> laravel::Result<()> {
    let statement = bank_reconciliation::ParsedStatement {
        file_kind: "csv",
        period_from: day.to_owned(),
        period_to: day.to_owned(),
        closing_balance_cents: None,
        closing_balance_date: None,
        currency: "BRL".to_owned(),
        bank_account_id: None,
        lines: vec![bank_reconciliation::StatementLine {
            posted_on: day.to_owned(),
            amount_cents: 10_000,
            bank_txn_id: "pix-1".to_owned(),
            memo: "PIX recebido".to_owned(),
        }],
    };
    let (account, receipt) = query!(
        "SELECT e.account_id,e.id FROM finance_charge_settlements s
         JOIN finance_entries e ON e.firm_id=s.firm_id AND e.id=s.entry_id
         WHERE s.firm_id={fx.firm_id} AND s.kind='receipt'"
    )
    .select_one_as::<(i64, i64)>()
    .await?
    .expect("the receipt");
    let imported = bank_reconciliation::import_statement(fx.firm_id, account, statement, member, user).await?;
    assert_eq!(imported.imported, 1);
    let lines = bank_reconciliation::statement_lines(fx.firm_id, account, "pendente").await?;
    let found = lines[0].suggestions.iter().map(|suggestion| suggestion.entry_id);
    assert_eq!(found.collect::<Vec<_>>(), [receipt]);
    Ok(())
}
