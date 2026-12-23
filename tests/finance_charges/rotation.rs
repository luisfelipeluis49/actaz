use super::*;

type ChargeRow = (i64, Option<String>, String, String);

struct RotatedRows {
    credentials: Encrypted<String>,
    token: Encrypted<String>,
    document: Encrypted<String>,
    address: Encrypted<String>,
    payload: Encrypted<String>,
    inbox: Encrypted<String>,
}

async fn seed_previous_key_rows(
    firm_id: i64,
    contact_id: i64,
    connection_id: i64,
    charge_id: i64,
    token: &str,
) -> laravel::Result<()> {
    let previous = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let credential_text = serde_json::to_string(&payments::Credentials {
        api_key: "rotated-secret".into(),
        environment: "sandbox".into(),
    })?;
    let old_credentials = previous.encrypt_string(&credential_text)?;
    let old_token = previous.encrypt_string(token)?;
    let old_document = previous.encrypt_string("52998224725")?;
    let old_payload = previous.encrypt_string("pix-copy-paste-private")?;
    query!("UPDATE payment_provider_connections SET credentials_encrypted={old_credentials},webhook_token_encrypted={old_token} WHERE firm_id={firm_id} AND id={connection_id}").update().await?;
    let old_address = previous.encrypt_string("{\"street\":\"Rua Inventada\"}")?;
    query!("UPDATE finance_contact_documents SET document_encrypted={old_document},address_encrypted={old_address} WHERE firm_id={firm_id} AND contact_id={contact_id}").update().await?;
    query!(
        "UPDATE finance_charges SET payment_payload_encrypted={old_payload} WHERE firm_id={firm_id} AND id={charge_id}"
    )
    .update()
    .await?;
    let old_inbox = previous.encrypt_string("{\"id\":\"rotation-event\"}")?;
    query!("INSERT INTO payment_webhook_inbox(firm_id,connection_id,provider,provider_event_id,payload_encrypted) VALUES({firm_id},{connection_id},'asaas','rotation-event',{old_inbox})").insert().await?;
    Ok(())
}

async fn read_rotated_rows(
    firm_id: i64,
    contact_id: i64,
    connection_id: i64,
    charge_id: i64,
) -> laravel::Result<RotatedRows> {
    let credentials = query!(
        "SELECT credentials_encrypted FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let token = query!("SELECT webhook_token_encrypted FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id}").scalar::<Encrypted<String>>().await?.unwrap();
    let document = query!(
        "SELECT document_encrypted FROM finance_contact_documents WHERE firm_id={firm_id} AND contact_id={contact_id}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let address = query!(
        "SELECT address_encrypted FROM finance_contact_documents WHERE firm_id={firm_id} AND contact_id={contact_id}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let payload =
        query!("SELECT payment_payload_encrypted FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    let inbox = query!("SELECT payload_encrypted FROM payment_webhook_inbox WHERE firm_id={firm_id} AND provider_event_id='rotation-event'").scalar::<Encrypted<String>>().await?.unwrap();
    Ok(RotatedRows {
        credentials,
        token,
        document,
        address,
        payload,
        inbox,
    })
}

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
    seed_previous_key_rows(firm.id, contact.id, connection_id, charge_id, &token).await?;

    app.command("sealed:rotate-keys").await.assert_successful();
    let rows = read_rotated_rows(firm.id, contact.id, connection_id, charge_id).await?;
    assert_eq!(
        serde_json::from_str::<payments::Credentials>(rows.credentials.as_str())?.api_key,
        "rotated-secret"
    );
    assert_eq!(rows.token.as_str(), token);
    assert_eq!(rows.document.as_str(), "52998224725");
    assert_eq!(rows.address.as_str(), "{\"street\":\"Rua Inventada\"}");
    assert_eq!(rows.payload.as_str(), "pix-copy-paste-private");
    assert_eq!(rows.inbox.as_str(), "{\"id\":\"rotation-event\"}");
    assert!(
        !rows.credentials.uses_previous_key()
            && !rows.token.uses_previous_key()
            && !rows.document.uses_previous_key()
            && !rows.address.uses_previous_key()
            && !rows.payload.uses_previous_key()
            && !rows.inbox.uses_previous_key()
    );
    Ok(())
}

async fn create_sealed_case(firm_id: i64, admin: &User) -> laravel::Result<LegalCase> {
    let mut sealed = create!(LegalCase::factory() { firm_id, title: "Ação trabalhista sigilosa" }).await?;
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
    Ok(sealed)
}

async fn assert_generic_description(firm_id: i64, charge_id: i64) -> laravel::Result<()> {
    let description =
        query!("SELECT generic_description FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    assert!(!description.contains("0001234-56"));
    assert!(!description.contains("Parte adversa"));
    assert!(!description.contains("confidencial"));
    assert!(!description.contains("Estratégia"));
    assert!(description.starts_with("Honorários advocatícios — Título nº"));
    Ok(())
}

async fn prepare_finance_only_viewer(firm_id: i64, sealed_case_id: i64) -> laravel::Result<User> {
    let viewer = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let viewer_profile = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={viewer.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!("INSERT INTO profile_permission(profile_id,permission_id) SELECT {viewer_profile},id FROM permissions WHERE key IN ('finance.view','finance.manage') ON CONFLICT DO NOTHING").insert().await?;
    query!("DELETE FROM profile_permission WHERE profile_id={viewer_profile} AND permission_id=(SELECT id FROM permissions WHERE key='law.cases.all.view')").delete().await?;
    query!(
        "DELETE FROM case_members WHERE firm_id={firm_id} AND legal_case_id={sealed_case_id} AND user_id={viewer.id}"
    )
    .delete()
    .await?;
    Ok(viewer)
}

async fn assert_viewer_cannot_see_sealed_charge(app: &Application, viewer: &User, title_id: i64, charge_id: i64) {
    let hidden_page = app.get(PAGE).acting_as(viewer).await;
    hidden_page
        .assert_header("cache-control", "private, no-store")
        .assert_ok()
        .assert_inertia()
        .missing("charges.0");
    app.post(format!("/erp/financeiro/titulos/{title_id}/cobrancas"))
        .acting_as(viewer)
        .json(json!({"kind":"pix","due_on":"2027-02-01"}))
        .await
        .assert_status(404);
    app.post(format!("/erp/financeiro/cobrancas/{charge_id}/cancelamento"))
        .acting_as(viewer)
        .await
        .assert_status(404);
}

#[laravel::test]
async fn sealed_case_title_never_enters_payer_visible_description_and_finance_policy_is_required(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let sealed = create_sealed_case(firm.id, &admin).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, Some(sealed.id), 10_000).await?;
    let (_, _) = connect(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    assert_generic_description(firm.id, charge_id).await?;
    app.get(PAGE)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("Erp/Finance/Charges")
        .missing("connection.credentials_encrypted");
    let viewer = prepare_finance_only_viewer(firm.id, sealed.id).await?;
    assert_viewer_cannot_see_sealed_charge(&app, &viewer, title_id, charge_id).await;
    Ok(())
}

async fn receive_event_for_connection(
    firm_id: i64,
    connection_id: i64,
    token: &str,
    event: serde_json::Value,
) -> laravel::Result<()> {
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, token).await?;
    payments::receive_webhook(&connection, event).await
}

async fn assert_provider_id_committed_before_retry(
    firm_id: i64,
    title_id: i64,
    fake: &payments::FakeProvider,
    admin_id: i64,
) -> laravel::Result<ChargeRow> {
    assert!(
        payments::create_charge(firm_id, title_id, "pix", None, "2027-02-01", fake, admin_id)
            .await
            .is_err()
    );
    let row = query!("SELECT id,provider_charge_id,status,external_reference FROM finance_charges WHERE firm_id={firm_id} AND title_id={title_id}")
        .select_one_as::<ChargeRow>()
        .await?
        .unwrap();
    assert!(
        row.1.is_some(),
        "provider id commits before retryable Pix instruction retrieval"
    );
    assert_eq!(row.2, "aguardando_dados");
    Ok(row)
}

async fn assert_retry_reuses_remote_charge(
    firm_id: i64,
    title_id: i64,
    fake: &payments::FakeProvider,
    admin_id: i64,
    row: &ChargeRow,
) -> laravel::Result<()> {
    let charge_id = payments::create_charge(firm_id, title_id, "pix", None, "2027-02-01", fake, admin_id).await?;
    assert_eq!(charge_id, row.0);
    assert_eq!(
        fake.charges.lock().unwrap().len(),
        1,
        "retry must not create a second provider charge"
    );
    assert_eq!(fake.requests.lock().unwrap()[0].external_reference, row.3);
    Ok(())
}

async fn confirm_before_provider_id(
    firm_id: i64,
    connection_id: i64,
    token: &str,
    title_id: i64,
    row: &ChargeRow,
    fake: &payments::FakeProvider,
) -> laravel::Result<()> {
    let charge_id = row.0;
    let provider_charge_id = row.1.as_deref().unwrap();
    mark_provider_paid(fake, provider_charge_id, provider_charge_id, 9_900);
    // Simulate the callback arriving before the create worker's provider-id commit.
    query!("UPDATE finance_charges SET provider_charge_id=NULL,status='criando',provider_creation_lease_until=now()+interval '10 minutes' WHERE firm_id={firm_id} AND id={charge_id}")
        .update()
        .await?;
    receive_event_for_connection(
        firm_id,
        connection_id,
        token,
        json!({
            "id":"evt-confirmed-before-provider-id","event":"PAYMENT_CONFIRMED",
            "payment":{"id":provider_charge_id,"externalReference":row.3}
        }),
    )
    .await?;
    payments::process_webhook_inbox(fake, 50).await?;
    assert_eq!(
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some(provider_charge_id),
        "a confirmed callback persists the provider id before the create worker retries"
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm_id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(0));
    Ok(())
}

async fn assert_retry_after_precommit_callback(
    firm_id: i64,
    title_id: i64,
    fake: &payments::FakeProvider,
    admin_id: i64,
    row: &ChargeRow,
) -> laravel::Result<()> {
    let charge_id = row.0;
    assert_eq!(
        payments::create_charge(firm_id, title_id, "pix", None, "2027-02-01", fake, admin_id).await?,
        charge_id
    );
    assert_eq!(
        fake.charges.lock().unwrap().len(),
        1,
        "retry after a pre-commit webhook reuses the remote charge"
    );
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("confirmado"),
        "a retry must not downgrade a confirmed callback"
    );
    Ok(())
}

async fn process_received_callback(
    firm_id: i64,
    connection_id: i64,
    token: &str,
    title_id: i64,
    row: &ChargeRow,
    fake: &payments::FakeProvider,
) -> laravel::Result<()> {
    let charge_id = row.0;
    let provider_charge_id = row.1.as_deref().unwrap();
    query!("UPDATE finance_charges SET provider_charge_id=NULL WHERE firm_id={firm_id} AND id={charge_id}")
        .update()
        .await?;
    receive_event_for_connection(
        firm_id,
        connection_id,
        token,
        json!({
            "id":"evt-before-provider-id","event":"PAYMENT_RECEIVED",
            "payment":{"id":provider_charge_id,"externalReference":row.3,"value":100.00,"currency":"BRL"}
        }),
    )
    .await?;
    let (one, two) = tokio::join!(
        payments::process_webhook_inbox(fake, 50),
        payments::process_webhook_inbox(fake, 50),
    );
    one?;
    two?;
    assert_eq!(query!("SELECT status FROM payment_webhook_inbox WHERE firm_id={firm_id} AND provider_event_id='evt-before-provider-id'").scalar::<String>().await?.as_deref(), Some("processado"));
    assert_eq!(
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some(provider_charge_id)
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm_id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(1));
    Ok(())
}

async fn finish_receipt_events(
    firm_id: i64,
    connection_id: i64,
    token: &str,
    row: &ChargeRow,
    fake: &payments::FakeProvider,
) -> laravel::Result<()> {
    let charge_id = row.0;
    let provider_charge_id = row.1.as_deref().unwrap();
    receive_event_for_connection(
        firm_id,
        connection_id,
        token,
        json!({
            "id":"evt-same-payment-different-event","event":"PAYMENT_RECEIVED",
            "payment":{"id":provider_charge_id,"externalReference":row.3,"value":100.00,"currency":"BRL"}
        }),
    )
    .await?;
    payments::process_webhook_inbox(fake, 50).await?;
    receive_event_for_connection(
        firm_id,
        connection_id,
        token,
        json!({
            "id":"evt-confirmed-after-received","event":"PAYMENT_CONFIRMED",
            "payment":{"id":provider_charge_id,"externalReference":row.3,"value":100.00,"currency":"BRL"}
        }),
    )
    .await?;
    payments::process_webhook_inbox(fake, 50).await?;
    assert_receipt_recorded(firm_id, charge_id, provider_charge_id).await
}

async fn assert_receipt_recorded(firm_id: i64, charge_id: i64, provider_charge_id: &str) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("recebido")
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm_id} AND provider_payment_id={provider_charge_id} AND kind='receipt'").scalar::<i64>().await?, Some(1));
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_webhook_inbox WHERE firm_id={firm_id} AND status='processado' AND charge_id={charge_id}").scalar::<i64>().await?, Some(4));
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

    let row = assert_provider_id_committed_before_retry(firm.id, title_id, &fake, admin.id).await?;
    assert_retry_reuses_remote_charge(firm.id, title_id, &fake, admin.id, &row).await?;
    confirm_before_provider_id(firm.id, connection_id, &token, title_id, &row, &fake).await?;
    assert_retry_after_precommit_callback(firm.id, title_id, &fake, admin.id, &row).await?;
    process_received_callback(firm.id, connection_id, &token, title_id, &row, &fake).await?;
    finish_receipt_events(firm.id, connection_id, &token, &row, &fake).await
}
