use super::*;

#[laravel::test]
async fn credential_rotation_during_remote_create_cancels_the_remote_charge_and_marks_local_error(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, _) = connect(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();
    *fake.account_identity.lock().unwrap() = "wallet-stable".into();
    payments::validate_connection(firm.id, connection_id, &fake).await?;
    fake.block_create.store(true, std::sync::atomic::Ordering::SeqCst);

    let create = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id);
    let rotate = async {
        fake.create_started.notified().await;
        let (charge_id, version_snapshot) = query!(
            "SELECT id,credential_version_snapshot FROM finance_charges WHERE firm_id={firm.id} AND title_id={title_id}"
        )
        .select_one_as::<(i64, i64)>()
        .await?
        .unwrap();
        let rotated = payments::Credentials {
            api_key: "test-rotated-same-account-key".into(),
            environment: "sandbox".into(),
        };
        payments::rotate_connection_credentials(firm.id, connection_id, rotated, "wallet-stable", admin.id).await?;
        assert_eq!(
            query!(
                "SELECT credential_version FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
            )
            .scalar::<i64>()
            .await?,
            Some(version_snapshot + 1)
        );
        fake.release_create.notify_one();
        Ok::<i64, laravel::Error>(charge_id)
    };
    let (created, charge_id) = tokio::join!(create, rotate);
    let charge_id = charge_id?;
    assert!(created.is_err());

    let saved = query!("SELECT status,provider_charge_id,last_error_code FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
        .select_one_as::<(String,Option<String>,Option<String>)>().await?.unwrap();
    assert_eq!(saved.0, "erro");
    assert_eq!(saved.2.as_deref(), Some("credentials_rotated_during_creation"));
    assert!(
        saved.1.is_some(),
        "persist the remote id before reporting the credential race"
    );
    assert_eq!(fake.cancelled_ids.lock().unwrap().as_slice(), &[saved.1.unwrap()]);
    Ok(())
}

#[laravel::test]
async fn cancellation_waits_for_creation_lease_then_finds_and_cancels_late_charge_without_unique_index_conflict(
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
    fake.block_create.store(true, std::sync::atomic::Ordering::SeqCst);
    let create = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id);
    let cancel_during_create = async {
        fake.create_started.notified().await;
        let charge_id = query!("SELECT id FROM finance_charges WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
        payments::cancel_charge(firm.id, charge_id, &fake, admin.id).await?;
        assert_eq!(
            payments::process_pending_cancellations(&fake, 50).await?,
            0,
            "a live provider create lease protects the in-flight remote request"
        );
        fake.release_create.notify_one();
        Ok::<i64, laravel::Error>(charge_id)
    };
    let (created, cancelled) = tokio::join!(create, cancel_during_create);
    let charge_id = cancelled?;
    assert_eq!(created?, charge_id);
    fake.block_create.store(false, std::sync::atomic::Ordering::SeqCst);
    query!("UPDATE finance_charges SET provider_creation_lease_until=now()-interval '1 second',cancellation_next_attempt_at=now() WHERE firm_id={firm.id} AND id={charge_id}").update().await?;
    assert_eq!(payments::process_pending_cancellations(&fake, 50).await?, 1);
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelado")
    );

    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    let provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    payments::receive_webhook(&connection, json!({"id":"evt-late-after-cancel","event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("pago_apos_cancelamento")
    );
    assert_eq!(query!("SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-late-after-cancel'").scalar::<String>().await?.as_deref(), Some("requer_conciliacao"));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={charge_id} AND kind='receipt'").scalar::<i64>().await?, Some(0));
    assert_eq!(query!("SELECT count(*)::bigint FROM tasks WHERE firm_id={firm.id} AND title='Pagamento recebido sem título em aberto — conciliar'").scalar::<i64>().await?, Some(1));
    let replacement = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    assert_ne!(
        replacement, charge_id,
        "late receipt status is excluded from the one-active-charge index"
    );
    Ok(())
}

#[laravel::test]
async fn expired_webhook_worker_cannot_commit_after_a_new_claim_replaces_its_token(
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
    let provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    mark_provider_paid(&fake, &provider_id, "provider-payment-stale-worker", 9_900);
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    payments::receive_webhook(&connection, json!({"id":"evt-stale-worker","event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":100.00,"currency":"BRL"}})).await?;
    fake.block_get.store(true, std::sync::atomic::Ordering::SeqCst);
    let worker = payments::process_webhook_inbox(&fake, 50);
    let reclaim = async {
        fake.get_started.notified().await;
        query!("UPDATE payment_webhook_inbox SET claim_token=gen_random_uuid(),processing_lease_until=now()+interval '5 minutes' WHERE firm_id={firm.id} AND provider_event_id='evt-stale-worker'").update().await?;
        fake.release_get.notify_one();
        Ok::<(), laravel::Error>(())
    };
    let (worker_result, reclaimed) = tokio::join!(worker, reclaim);
    reclaimed?;
    assert_eq!(worker_result?, 0);
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(0));
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("pendente")
    );

    fake.block_get.store(false, std::sync::atomic::Ordering::SeqCst);
    query!("UPDATE payment_webhook_inbox SET status='pendente',claim_token=NULL,processing_lease_until=NULL,next_attempt_at=now() WHERE firm_id={firm.id} AND provider_event_id='evt-stale-worker'").update().await?;
    assert_eq!(payments::process_webhook_inbox(&fake, 50).await?, 1);
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(1));
    Ok(())
}

#[laravel::test]
async fn concurrent_provider_receipt_and_title_cancellation_finish_without_deadlock_or_double_booking(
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
    let provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    mark_provider_paid(&fake, &provider_id, "provider-payment-cancel-race", 9_900);
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    payments::receive_webhook(&connection, json!({"id":"evt-cancel-race","event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":100.00,"currency":"BRL"}})).await?;

    let (cancel, worker) = tokio::join!(
        finance::cancel_title(firm.id, title_id, "Corrida de cancelamento", admin.id),
        payments::process_webhook_inbox(&fake, 50),
    );
    worker?;
    let receipts = query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={charge_id} AND kind='receipt'").scalar::<i64>().await?.unwrap_or(0);
    if cancel.is_ok() {
        assert_eq!(receipts, 0);
        assert_eq!(
            query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
                .scalar::<String>()
                .await?
                .as_deref(),
            Some("pago_apos_cancelamento")
        );
        assert_eq!(query!("SELECT count(*)::bigint FROM payment_event_tasks WHERE firm_id={firm.id} AND charge_id={charge_id} AND task_kind='reconcile_unmatched_receipt'").scalar::<i64>().await?, Some(1));
    } else {
        assert_eq!(receipts, 1);
        assert_eq!(
            query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
                .scalar::<String>()
                .await?
                .as_deref(),
            Some("recebido")
        );
    }
    assert!(receipts <= 1);
    Ok(())
}
