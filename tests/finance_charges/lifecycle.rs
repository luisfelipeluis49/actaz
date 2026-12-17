use super::*;

#[laravel::test]
async fn crm_merge_reassigns_charge_and_retention_erasure_wipes_payer_snapshot_but_keeps_ledger(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let source = payer(firm.id).await?;
    let target = payer(firm.id).await?;
    document(firm.id, source.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, source.id, None, 10_000).await?;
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
    {
        let mut charges = fake.charges.lock().unwrap();
        charges[0].status = "RECEIVED".into();
        charges[0].net_cents = Some(9_950);
        charges[0].payment_id = Some("provider-payment-retention".into());
        charges[0].paid_on = Some("2027-01-20".into());
    }
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    payments::receive_webhook(&connection, json!({"id":"evt-retention","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={charge_id} AND kind='receipt'").scalar::<i64>().await?, Some(1));

    contact_merge::merge(&admin, firm.id, source.id, target.id).await?;
    assert_eq!(
        query!("SELECT contact_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<i64>()
            .await?,
        Some(target.id)
    );
    assert_eq!(query!("SELECT metadata->'moved'->>'finance_charges' FROM activity_log WHERE firm_id={firm.id} AND action='crm.contact.merged' AND subject_id={target.id}").scalar::<String>().await?.as_deref(), Some("1"));
    let closed_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(target.id), title: "Caso encerrado para retenção" }).await?;
    query!(
        "UPDATE legal_cases SET status='closed',closed_on='2027-01-01' WHERE firm_id={firm.id} AND id={closed_case.id}"
    )
    .update()
    .await?;
    assert_eq!(crm_retention::sweep_firm(firm.id, date(2033, 1, 1)).await?, 1);
    let erased = query!("SELECT contact_id,payer_name_encrypted,payer_document_encrypted FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
        .select_one_as::<(Option<i64>,Option<String>,Option<String>)>()
        .await?
        .unwrap();
    assert_eq!(erased, (None, None, None));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={charge_id} AND kind='receipt'").scalar::<i64>().await?, Some(1));
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm.id} AND s.charge_id={charge_id} AND s.kind='receipt'").scalar::<i64>().await?, Some(10_000));
    Ok(())
}

#[laravel::test]
async fn partial_receipts_use_title_fee_snapshots_and_zero_fee_creates_no_fee_entry(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let partial_title = receivable(firm.id, &admin, membership_id, contact.id, None, 30_000).await?;
    query!("UPDATE finance_title_charges SET multa_bps=250,encargos_mode='contratual',contratual_monthly_bps=125 WHERE firm_id={firm.id} AND title_id={partial_title}").update().await?;
    finance::settle_title(
        firm.id,
        partial_title,
        finance::NewSettlement {
            account_id,
            principal_cents: 10_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-01-10",
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let zero_fee_title = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    query!("UPDATE finance_title_charges SET multa_bps=150,encargos_mode='legal',contratual_monthly_bps=NULL WHERE firm_id={firm.id} AND title_id={zero_fee_title}").update().await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    let fake = payments::FakeProvider::default();
    let partial_charge = payments::create_charge(
        firm.id,
        partial_title,
        "pix",
        Some(10_000),
        "2027-02-01",
        &fake,
        admin.id,
    )
    .await?;
    assert_eq!(fake.requests.lock().unwrap()[0].multa_bps, 250);
    assert_eq!(fake.requests.lock().unwrap()[0].interest_monthly_bps, 125);
    let zero_fee_charge =
        payments::create_charge(firm.id, zero_fee_title, "pix", None, "2027-02-01", &fake, admin.id).await?;
    assert_eq!(fake.requests.lock().unwrap()[1].multa_bps, 150);
    assert_eq!(
        fake.requests.lock().unwrap()[1].interest_monthly_bps,
        0,
        "legal IPCA plus legal rate remains computed in ActaZ"
    );
    let partial_provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={partial_charge}")
            .scalar::<String>()
            .await?
            .unwrap();
    let zero_fee_provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={zero_fee_charge}")
            .scalar::<String>()
            .await?
            .unwrap();
    mark_provider_paid(&fake, &partial_provider_id, "provider-payment-partial", 10_400);
    mark_provider_paid(&fake, &zero_fee_provider_id, "provider-payment-zero-fee", 10_000);
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    for (event_id, provider_id, cents) in [
        ("evt-partial-fee", partial_provider_id.as_str(), 105.00),
        ("evt-zero-fee", zero_fee_provider_id.as_str(), 100.00),
    ] {
        payments::receive_webhook(&connection, json!({"id":event_id,"event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":cents,"currency":"BRL"}})).await?;
    }
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm.id} AND s.charge_id={partial_charge} AND s.kind='receipt'").scalar::<i64>().await?, Some(10_500));
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm.id} AND s.charge_id={partial_charge} AND s.kind='fee'").scalar::<i64>().await?, Some(100));
    assert_eq!(query!("SELECT principal_cents,acrescimo_cents FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={partial_title} AND reversed_by_entry_id IS NULL ORDER BY id DESC LIMIT 1").select_one_as::<(i64,i64)>().await?, Some((10_000,500)));
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm.id} AND s.charge_id={zero_fee_charge} AND s.kind='receipt'").scalar::<i64>().await?, Some(10_000));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={zero_fee_charge} AND kind='fee'").scalar::<i64>().await?, Some(0));
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm.id} AND id={partial_title}")
            .scalar::<i64>()
            .await?,
        Some(30_000)
    );
    assert_eq!(query!("SELECT amount_cents-COALESCE((SELECT sum(principal_cents) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={partial_title} AND reversed_by_entry_id IS NULL),0) FROM finance_titles WHERE firm_id={firm.id} AND id={partial_title}").scalar::<i64>().await?, Some(10_000));
    Ok(())
}

#[laravel::test]
async fn title_lifecycle_cancels_provider_charge_and_unmatched_received_payments_require_reconciliation(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    let fake = payments::FakeProvider::default();

    let cancelled_title = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let cancelled_charge =
        payments::create_charge(firm.id, cancelled_title, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let cancelled_provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={cancelled_charge}")
            .scalar::<String>()
            .await?
            .unwrap();
    mark_provider_paid(&fake, &cancelled_provider_id, "provider-payment-cancelled-title", 9_900);
    finance::cancel_title(firm.id, cancelled_title, "Cancelamento administrativo", admin.id).await?;
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={cancelled_charge}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelamento_pendente")
    );

    let paid_title = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let paid_charge = payments::create_charge(firm.id, paid_title, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let paid_provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={paid_charge}")
            .scalar::<String>()
            .await?
            .unwrap();
    mark_provider_paid(&fake, &paid_provider_id, "provider-payment-already-paid", 9_900);
    finance::settle_title(
        firm.id,
        paid_title,
        finance::NewSettlement {
            account_id,
            principal_cents: 10_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-01-10",
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={paid_charge}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelamento_pendente")
    );

    let partial_title = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let partial_charge =
        payments::create_charge(firm.id, partial_title, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let partial_provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={partial_charge}")
            .scalar::<String>()
            .await?
            .unwrap();
    mark_provider_paid(&fake, &partial_provider_id, "provider-payment-over-remaining", 9_900);
    finance::settle_title(
        firm.id,
        partial_title,
        finance::NewSettlement {
            account_id,
            principal_cents: 6_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-01-10",
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(payments::process_pending_cancellations(&fake, 50).await?, 2);
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charges WHERE firm_id={firm.id} AND id IN ({cancelled_charge},{paid_charge}) AND status='cancelado'").scalar::<i64>().await?, Some(2));

    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    for (event, provider_id) in [
        ("evt-title-cancelled", cancelled_provider_id.as_str()),
        ("evt-title-fully-paid", paid_provider_id.as_str()),
        ("evt-title-over-remaining", partial_provider_id.as_str()),
    ] {
        payments::receive_webhook(
            &connection,
            json!({"id":event,"event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":100.00,"currency":"BRL"}}),
        )
        .await?;
    }
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id IN ('evt-title-cancelled','evt-title-fully-paid','evt-title-over-remaining') AND status='requer_conciliacao'").scalar::<i64>().await?, Some(3));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charges WHERE firm_id={firm.id} AND id IN ({cancelled_charge},{paid_charge}) AND status='pago_apos_cancelamento'").scalar::<i64>().await?, Some(2));
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={partial_charge}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("requer_conciliacao")
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_event_tasks WHERE firm_id={firm.id} AND task_kind='reconcile_unmatched_receipt' AND charge_id IN ({cancelled_charge},{paid_charge},{partial_charge})").scalar::<i64>().await?, Some(3));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id IN ({cancelled_charge},{paid_charge},{partial_charge}) AND kind='receipt'").scalar::<i64>().await?, Some(0));
    payments::receive_webhook(&connection, json!({"id":"evt-title-cancelled-duplicate","event":"PAYMENT_RECEIVED","payment":{"id":cancelled_provider_id,"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT count(*)::bigint FROM tasks WHERE firm_id={firm.id} AND title='Pagamento recebido sem título em aberto — conciliar'").scalar::<i64>().await?, Some(3));

    let failure_title = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let failure_charge =
        payments::create_charge(firm.id, failure_title, "pix", None, "2027-02-01", &fake, admin.id).await?;
    finance::cancel_title(firm.id, failure_title, "Cancelamento com indisponibilidade", admin.id).await?;
    *fake.cancel_failures_remaining.lock().unwrap() = 8;
    for _ in 0..8 {
        query!("UPDATE finance_charges SET cancellation_next_attempt_at=now() WHERE firm_id={firm.id} AND id={failure_charge}").update().await?;
        payments::process_pending_cancellations(&fake, 50).await?;
    }
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={failure_charge}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("erro")
    );
    assert_eq!(
        query!("SELECT cancellation_attempts FROM finance_charges WHERE firm_id={firm.id} AND id={failure_charge}")
            .scalar::<i16>()
            .await?,
        Some(8)
    );
    let admin_page = app.get(PAGE).acting_as(&admin).await;
    assert!(
        admin_page.assert_inertia().page().props["inbox_errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["kind"] == "cancelamento")
    );
    Ok(())
}
