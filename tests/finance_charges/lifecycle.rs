use super::*;

async fn assert_retention_erasure(firm_id: i64, charge_id: i64) -> laravel::Result<()> {
    let erased = query!("SELECT contact_id,payer_name_encrypted,payer_document_encrypted FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
        .select_one_as::<(Option<i64>,Option<String>,Option<String>)>()
        .await?
        .unwrap();
    assert_eq!(erased, (None, None, None));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm_id} AND charge_id={charge_id} AND kind='receipt'").scalar::<i64>().await?, Some(1));
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm_id} AND s.charge_id={charge_id} AND s.kind='receipt'").scalar::<i64>().await?, Some(10_000));
    Ok(())
}

#[laravel::test]
async fn crm_merge_reassigns_charge_and_retention_erasure_wipes_payer_snapshot_but_keeps_ledger(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let source = payer(firm.id).await?;
    let target = payer(firm.id).await?;
    let fake = payments::FakeProvider::default();
    let fx = pix_fixture(firm.id, &admin, membership_id, source.id, &fake, true).await?;
    mark_provider_paid(&fake, &fx.provider_charge_id, "provider-payment-retention", 9_950);
    deliver(&fx, &fake, json!({"id":"evt-retention","event":"PAYMENT_RECEIVED","payment":{"id":fx.provider_charge_id,"value":100.00,"currency":"BRL"}})).await?;
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={fx.charge_id} AND kind='receipt'").scalar::<i64>().await?, Some(1));

    contact_merge::merge(&admin, firm.id, source.id, target.id).await?;
    assert_eq!(
        query!("SELECT contact_id FROM finance_charges WHERE firm_id={firm.id} AND id={fx.charge_id}")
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
    assert_retention_erasure(firm.id, fx.charge_id).await
}

/// Partial title with a settled principal and a zero-fee title, both with provider snapshots.
async fn fee_snapshot_titles(
    firm_id: i64,
    admin: &User,
    membership_id: i64,
    contact_id: i64,
    account_id: i64,
) -> laravel::Result<(i64, i64)> {
    let partial_title = receivable(firm_id, admin, membership_id, contact_id, None, 30_000).await?;
    query!("UPDATE finance_title_charges SET multa_bps=250,encargos_mode='contratual',contratual_monthly_bps=125 WHERE firm_id={firm_id} AND title_id={partial_title}").update().await?;
    finance::settle_title(
        firm_id,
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
    let zero_fee_title = receivable(firm_id, admin, membership_id, contact_id, None, 10_000).await?;
    query!("UPDATE finance_title_charges SET multa_bps=150,encargos_mode='legal',contratual_monthly_bps=NULL WHERE firm_id={firm_id} AND title_id={zero_fee_title}").update().await?;
    Ok((partial_title, zero_fee_title))
}

async fn fee_snapshot_charges(
    firm_id: i64,
    admin: &User,
    fake: &payments::FakeProvider,
    partial_title: i64,
    zero_fee_title: i64,
) -> laravel::Result<(i64, i64)> {
    let partial_charge = payments::create_charge(
        firm_id,
        partial_title,
        "pix",
        Some(10_000),
        "2027-02-01",
        fake,
        admin.id,
    )
    .await?;
    assert_eq!(fake.requests.lock().unwrap()[0].multa_bps, 250);
    assert_eq!(fake.requests.lock().unwrap()[0].interest_monthly_bps, 125);
    let zero_fee_charge =
        payments::create_charge(firm_id, zero_fee_title, "pix", None, "2027-02-01", fake, admin.id).await?;
    assert_eq!(fake.requests.lock().unwrap()[1].multa_bps, 150);
    assert_eq!(
        fake.requests.lock().unwrap()[1].interest_monthly_bps,
        0,
        "legal IPCA plus legal rate remains computed in ActaZ"
    );
    Ok((partial_charge, zero_fee_charge))
}

async fn assert_fee_snapshot_settlements(
    firm_id: i64,
    partial_charge: i64,
    zero_fee_charge: i64,
    partial_title: i64,
) -> laravel::Result<()> {
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm_id} AND s.charge_id={partial_charge} AND s.kind='receipt'").scalar::<i64>().await?, Some(10_500));
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm_id} AND s.charge_id={partial_charge} AND s.kind='fee'").scalar::<i64>().await?, Some(100));
    assert_eq!(query!("SELECT principal_cents,acrescimo_cents FROM finance_title_settlements WHERE firm_id={firm_id} AND title_id={partial_title} AND reversed_by_entry_id IS NULL ORDER BY id DESC LIMIT 1").select_one_as::<(i64,i64)>().await?, Some((10_000,500)));
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm_id} AND s.charge_id={zero_fee_charge} AND s.kind='receipt'").scalar::<i64>().await?, Some(10_000));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm_id} AND charge_id={zero_fee_charge} AND kind='fee'").scalar::<i64>().await?, Some(0));
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm_id} AND id={partial_title}")
            .scalar::<i64>()
            .await?,
        Some(30_000)
    );
    assert_eq!(query!("SELECT amount_cents-COALESCE((SELECT sum(principal_cents) FROM finance_title_settlements WHERE firm_id={firm_id} AND title_id={partial_title} AND reversed_by_entry_id IS NULL),0) FROM finance_titles WHERE firm_id={firm_id} AND id={partial_title}").scalar::<i64>().await?, Some(10_000));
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
    let (partial_title, zero_fee_title) =
        fee_snapshot_titles(firm.id, &admin, membership_id, contact.id, account_id).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    let fake = payments::FakeProvider::default();
    let (partial_charge, zero_fee_charge) =
        fee_snapshot_charges(firm.id, &admin, &fake, partial_title, zero_fee_title).await?;
    let partial_provider_id = provider_charge_id(firm.id, partial_charge).await?;
    let zero_fee_provider_id = provider_charge_id(firm.id, zero_fee_charge).await?;
    mark_provider_paid(&fake, &partial_provider_id, "provider-payment-partial", 10_400);
    mark_provider_paid(&fake, &zero_fee_provider_id, "provider-payment-zero-fee", 10_000);
    let public_id = public_id_of(firm.id, connection_id).await?;
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    for (event_id, provider_id, cents) in [
        ("evt-partial-fee", partial_provider_id.as_str(), 105.00),
        ("evt-zero-fee", zero_fee_provider_id.as_str(), 100.00),
    ] {
        payments::receive_webhook(&connection, json!({"id":event_id,"event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":cents,"currency":"BRL"}})).await?;
    }
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_fee_snapshot_settlements(firm.id, partial_charge, zero_fee_charge, partial_title).await
}

/// Pays a charge through the provider fake and records the title settlement.
async fn settle_principal(
    firm_id: i64,
    admin: &User,
    membership_id: i64,
    account_id: i64,
    title_id: i64,
    principal_cents: i64,
) -> laravel::Result<()> {
    finance::settle_title(
        firm_id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-01-10",
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

async fn assert_unmatched_receipts_flagged(
    firm_id: i64,
    fake: &payments::FakeProvider,
    connection_id: i64,
    token: &str,
    providers: [&str; 3],
) -> laravel::Result<()> {
    let public_id = public_id_of(firm_id, connection_id).await?;
    let connection = payments::authenticate_webhook(&public_id, token).await?;
    let [cancelled_provider_id, paid_provider_id, partial_provider_id] = providers;
    for (event, provider_id) in [
        ("evt-title-cancelled", cancelled_provider_id),
        ("evt-title-fully-paid", paid_provider_id),
        ("evt-title-over-remaining", partial_provider_id),
    ] {
        payments::receive_webhook(
            &connection,
            json!({"id":event,"event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":100.00,"currency":"BRL"}}),
        )
        .await?;
    }
    payments::process_webhook_inbox(fake, 50).await?;
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_webhook_inbox WHERE firm_id={firm_id} AND provider_event_id IN ('evt-title-cancelled','evt-title-fully-paid','evt-title-over-remaining') AND status='requer_conciliacao'").scalar::<i64>().await?, Some(3));
    Ok(())
}

async fn assert_unmatched_receipts_settled_nothing(firm_id: i64, charges: [i64; 3]) -> laravel::Result<()> {
    let [cancelled_charge, paid_charge, partial_charge] = charges;
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charges WHERE firm_id={firm_id} AND id IN ({cancelled_charge},{paid_charge}) AND status='pago_apos_cancelamento'").scalar::<i64>().await?, Some(2));
    assert_charge_status(firm_id, partial_charge, "requer_conciliacao").await?;
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_event_tasks WHERE firm_id={firm_id} AND task_kind='reconcile_unmatched_receipt' AND charge_id IN ({cancelled_charge},{paid_charge},{partial_charge})").scalar::<i64>().await?, Some(3));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm_id} AND charge_id IN ({cancelled_charge},{paid_charge},{partial_charge}) AND kind='receipt'").scalar::<i64>().await?, Some(0));
    Ok(())
}

async fn assert_cancellation_failures_exhausted(
    app: &Application,
    firm_id: i64,
    admin: &User,
    fake: &payments::FakeProvider,
    failure_charge: i64,
) -> laravel::Result<()> {
    *fake.cancel_failures_remaining.lock().unwrap() = 8;
    for _ in 0..8 {
        query!("UPDATE finance_charges SET cancellation_next_attempt_at=now() WHERE firm_id={firm_id} AND id={failure_charge}").update().await?;
        payments::process_pending_cancellations(fake, 50).await?;
    }
    assert_charge_status(firm_id, failure_charge, "erro").await?;
    assert_eq!(
        query!("SELECT cancellation_attempts FROM finance_charges WHERE firm_id={firm_id} AND id={failure_charge}")
            .scalar::<i16>()
            .await?,
        Some(8)
    );
    let admin_page = app.get(PAGE).acting_as(admin).await;
    assert!(
        admin_page.assert_inertia().page().props["inbox_errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["kind"] == "cancelamento")
    );
    Ok(())
}

async fn assert_duplicate_unmatched_payment(
    firm_id: i64,
    connection_id: i64,
    token: &str,
    fake: &payments::FakeProvider,
    provider_id: &str,
) -> laravel::Result<()> {
    deliver_raw(firm_id, connection_id, token, fake, json!({"id":"evt-title-cancelled-duplicate","event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":100.00,"currency":"BRL"}})).await?;
    assert_eq!(query!("SELECT count(*)::bigint FROM tasks WHERE firm_id={firm_id} AND title='Pagamento recebido sem título em aberto — conciliar'").scalar::<i64>().await?, Some(3));
    Ok(())
}

async fn assert_failed_cancellation_exhausted(
    app: &Application,
    firm_id: i64,
    admin: &User,
    membership_id: i64,
    contact_id: i64,
    fake: &payments::FakeProvider,
) -> laravel::Result<()> {
    let (failure_title, failure_charge, _) = titled_charge(firm_id, admin, membership_id, contact_id, fake).await?;
    finance::cancel_title(firm_id, failure_title, "Cancelamento com indisponibilidade", admin.id).await?;
    assert_cancellation_failures_exhausted(app, firm_id, admin, fake, failure_charge).await
}

#[laravel::test]
async fn title_lifecycle_cancels_provider_charge_and_unmatched_received_payments_require_reconciliation(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let (connection_id, token) = connected_production(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();

    let (cancelled_title, cancelled_charge, cancelled_provider_id) =
        titled_charge(firm.id, &admin, membership_id, contact.id, &fake).await?;
    mark_provider_paid(&fake, &cancelled_provider_id, "provider-payment-cancelled-title", 9_900);
    finance::cancel_title(firm.id, cancelled_title, "Cancelamento administrativo", admin.id).await?;
    assert_charge_status(firm.id, cancelled_charge, "cancelamento_pendente").await?;

    let (paid_title, paid_charge, paid_provider_id) =
        titled_charge(firm.id, &admin, membership_id, contact.id, &fake).await?;
    mark_provider_paid(&fake, &paid_provider_id, "provider-payment-already-paid", 9_900);
    settle_principal(firm.id, &admin, membership_id, account_id, paid_title, 10_000).await?;
    assert_charge_status(firm.id, paid_charge, "cancelamento_pendente").await?;

    let (partial_title, partial_charge, partial_provider_id) =
        titled_charge(firm.id, &admin, membership_id, contact.id, &fake).await?;
    mark_provider_paid(&fake, &partial_provider_id, "provider-payment-over-remaining", 9_900);
    settle_principal(firm.id, &admin, membership_id, account_id, partial_title, 6_000).await?;
    assert_eq!(payments::process_pending_cancellations(&fake, 50).await?, 2);
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charges WHERE firm_id={firm.id} AND id IN ({cancelled_charge},{paid_charge}) AND status='cancelado'").scalar::<i64>().await?, Some(2));

    let providers = [
        cancelled_provider_id.as_str(),
        paid_provider_id.as_str(),
        partial_provider_id.as_str(),
    ];
    assert_unmatched_receipts_flagged(firm.id, &fake, connection_id, &token, providers).await?;
    assert_unmatched_receipts_settled_nothing(firm.id, [cancelled_charge, paid_charge, partial_charge]).await?;
    assert_duplicate_unmatched_payment(firm.id, connection_id, &token, &fake, &cancelled_provider_id).await?;
    assert_failed_cancellation_exhausted(&app, firm.id, &admin, membership_id, contact.id, &fake).await
}
