use super::*;

#[laravel::test(app = app_with_previous_key)]
async fn sealed_key_rotation_rewraps_provider_credentials_webhook_token_payer_and_payment_payload(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let previous = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let credential_text = serde_json::to_string(&payments::Credentials {
        api_key: "rotated-secret".into(),
        environment: "sandbox".into(),
    })?;
    let old_credentials = previous.encrypt_string(&credential_text)?;
    let old_token = previous.encrypt_string(&token)?;
    let old_document = previous.encrypt_string("52998224725")?;
    let old_payload = previous.encrypt_string("pix-copy-paste-private")?;
    query!("UPDATE payment_provider_connections SET credentials_encrypted={old_credentials},webhook_token_encrypted={old_token} WHERE firm_id={firm.id} AND id={connection_id}").update().await?;
    query!("UPDATE finance_contact_documents SET document_encrypted={old_document} WHERE firm_id={firm.id} AND contact_id={contact.id}").update().await?;
    query!(
        "UPDATE finance_charges SET payment_payload_encrypted={old_payload} WHERE firm_id={firm.id} AND id={charge_id}"
    )
    .update()
    .await?;
    let old_inbox = previous.encrypt_string("{\"id\":\"rotation-event\"}")?;
    query!("INSERT INTO payment_webhook_inbox(firm_id,connection_id,provider,provider_event_id,payload_encrypted) VALUES({firm.id},{connection_id},'asaas','rotation-event',{old_inbox})").insert().await?;

    app.command("sealed:rotate-keys").await.assert_successful();
    let credentials = query!(
        "SELECT credentials_encrypted FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let new_token = query!("SELECT webhook_token_encrypted FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}").scalar::<Encrypted<String>>().await?.unwrap();
    let new_document = query!(
        "SELECT document_encrypted FROM finance_contact_documents WHERE firm_id={firm.id} AND contact_id={contact.id}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let new_payload =
        query!("SELECT payment_payload_encrypted FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    let new_inbox = query!("SELECT payload_encrypted FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='rotation-event'").scalar::<Encrypted<String>>().await?.unwrap();
    assert_eq!(
        serde_json::from_str::<payments::Credentials>(credentials.as_str())?.api_key,
        "rotated-secret"
    );
    assert_eq!(new_token.as_str(), token);
    assert_eq!(new_document.as_str(), "52998224725");
    assert_eq!(new_payload.as_str(), "pix-copy-paste-private");
    assert_eq!(new_inbox.as_str(), "{\"id\":\"rotation-event\"}");
    assert!(
        !credentials.uses_previous_key()
            && !new_token.uses_previous_key()
            && !new_document.uses_previous_key()
            && !new_payload.uses_previous_key()
            && !new_inbox.uses_previous_key()
    );
    Ok(())
}

#[laravel::test]
async fn sealed_case_title_never_enters_payer_visible_description_and_finance_policy_is_required(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let mut sealed = create!(LegalCase::factory() { firm_id: firm.id, title: "Ação trabalhista sigilosa" }).await?;
    sealed
        .write_text(
            app::models::legal_case::CaseText {
                title: "Ação trabalhista sigilosa".into(),
                case_number: Some("0001234-56.2026.8.26.0100".into()),
                subject: Some("Fato confidencial".into()),
                opposing_party: Some("Parte adversa".into()),
                description: Some("Estratégia reservada".into()),
            },
            false,
        )
        .await?;
    sealed.seal(admin.id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, Some(sealed.id), 10_000).await?;
    let (_, _) = connect(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let description =
        query!("SELECT generic_description FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    assert!(!description.contains("0001234-56"));
    assert!(!description.contains("Parte adversa"));
    assert!(!description.contains("confidencial"));
    assert!(!description.contains("Estratégia"));
    assert!(description.starts_with("Honorários advocatícios — Título nº"));
    app.get(PAGE)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("Erp/Finance/Charges")
        .missing("connection.credentials_encrypted");
    let viewer = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let viewer_profile = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm.id} AND user_id={viewer.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!("INSERT INTO profile_permission(profile_id,permission_id) SELECT {viewer_profile},id FROM permissions WHERE key IN ('finance.view','finance.manage') ON CONFLICT DO NOTHING").insert().await?;
    query!("DELETE FROM profile_permission WHERE profile_id={viewer_profile} AND permission_id=(SELECT id FROM permissions WHERE key='law.cases.all.view')").delete().await?;
    query!("DELETE FROM case_members WHERE firm_id={firm.id} AND legal_case_id={sealed.id} AND user_id={viewer.id}")
        .delete()
        .await?;
    let hidden_page = app.get(PAGE).acting_as(&viewer).await;
    hidden_page
        .assert_header("cache-control", "private, no-store")
        .assert_ok()
        .assert_inertia()
        .missing("charges.0");
    app.post(format!("/erp/financeiro/titulos/{title_id}/cobrancas"))
        .acting_as(&viewer)
        .json(json!({"kind":"pix","due_on":"2027-02-01"}))
        .await
        .assert_status(404);
    app.post(format!("/erp/financeiro/cobrancas/{charge_id}/cancelamento"))
        .acting_as(&viewer)
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test]
async fn provider_creation_recovers_after_qr_timeout_and_webhook_matches_external_reference(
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
    *fake.get_failures_remaining.lock().unwrap() = 1;

    assert!(
        payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id)
            .await
            .is_err()
    );
    let row = query!("SELECT id,provider_charge_id,status,external_reference FROM finance_charges WHERE firm_id={firm.id} AND title_id={title_id}")
        .select_one_as::<(i64, Option<String>, String, String)>()
        .await?
        .unwrap();
    assert!(
        row.1.is_some(),
        "provider id commits before retryable Pix instruction retrieval"
    );
    assert_eq!(row.2, "aguardando_dados");
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    assert_eq!(charge_id, row.0);
    assert_eq!(
        fake.charges.lock().unwrap().len(),
        1,
        "retry must not create a second provider charge"
    );
    assert_eq!(fake.requests.lock().unwrap()[0].external_reference, row.3);

    let provider_charge_id = row.1.unwrap();
    {
        let mut charges = fake.charges.lock().unwrap();
        charges[0].status = "RECEIVED".into();
        charges[0].net_cents = Some(9_900);
        charges[0].payment_id = Some(provider_charge_id.clone());
        charges[0].paid_on = Some("2027-01-20".into());
    }
    // Simulate the callback arriving before the create worker's provider-id commit.
    query!("UPDATE finance_charges SET provider_charge_id=NULL,status='criando',provider_creation_lease_until=now()+interval '10 minutes' WHERE firm_id={firm.id} AND id={charge_id}")
        .update()
        .await?;
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    payments::receive_webhook(
        &connection,
        json!({
            "id":"evt-confirmed-before-provider-id","event":"PAYMENT_CONFIRMED",
            "payment":{"id":provider_charge_id,"externalReference":row.3}
        }),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some(provider_charge_id.as_str()),
        "a confirmed callback persists the provider id before the create worker retries"
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(0));
    assert_eq!(
        payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?,
        charge_id
    );
    assert_eq!(
        fake.charges.lock().unwrap().len(),
        1,
        "retry after a pre-commit webhook reuses the remote charge"
    );
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("confirmado"),
        "a retry must not downgrade a confirmed callback"
    );
    query!("UPDATE finance_charges SET provider_charge_id=NULL WHERE firm_id={firm.id} AND id={charge_id}")
        .update()
        .await?;
    payments::receive_webhook(
        &connection,
        json!({
            "id":"evt-before-provider-id","event":"PAYMENT_RECEIVED",
            "payment":{"id":provider_charge_id,"externalReference":row.3,"value":100.00,"currency":"BRL"}
        }),
    )
    .await?;
    let (one, two) = tokio::join!(
        payments::process_webhook_inbox(&fake, 50),
        payments::process_webhook_inbox(&fake, 50),
    );
    one?;
    two?;
    assert_eq!(query!("SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-before-provider-id'").scalar::<String>().await?.as_deref(), Some("processado"));
    assert_eq!(
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some(provider_charge_id.as_str())
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(1));

    payments::receive_webhook(
        &connection,
        json!({
            "id":"evt-same-payment-different-event","event":"PAYMENT_RECEIVED",
            "payment":{"id":provider_charge_id,"externalReference":row.3,"value":100.00,"currency":"BRL"}
        }),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    payments::receive_webhook(
        &connection,
        json!({
            "id":"evt-confirmed-after-received","event":"PAYMENT_CONFIRMED",
            "payment":{"id":provider_charge_id,"externalReference":row.3,"value":100.00,"currency":"BRL"}
        }),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("recebido")
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND provider_payment_id={provider_charge_id} AND kind='receipt'").scalar::<i64>().await?, Some(1));
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_webhook_inbox WHERE firm_id={firm.id} AND status='processado' AND charge_id={charge_id}").scalar::<i64>().await?, Some(4));
    Ok(())
}
